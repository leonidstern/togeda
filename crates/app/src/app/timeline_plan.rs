//! The Plan row (web planEdit.ts, plan.ts; Headers.tsx PlanRow): one row under the ruler (below the tempo track) with the
//! person's intent for the song in words, for Claude to write the parts to. Along its top the sections with their vibe
//! words, under them the marks written on phrase lines ("hats in"), then one tension line: drag a point up or down
//! (Shift: fine) or sideways onto another phrase line (Shift: any bar); double-click adds one, double-click or
//! Option-click on a point removes it. A drag across the row selects bars on phrase lines; the right-click menu asks
//! Claude about them or locks them from Claude (the lock shades down every track). It shows when the project has a
//! plan, until the person chooses (prefs `planRow`; View › Show or Hide Plan). Kept in meta `scorePlan`
//! (editor_core/plan_row.rs); the Tension line only, as the web's simpler row B.
use super::{Timeline, RULER_H};
use crate::kit::field::{FieldEvent, TextField};
use crate::kit::menu::MenuItem;
use crate::panels::state::Draft;
use crate::plan_row::{self as pr, Energy, Level, Zone};
use gpui::{prelude::*, Context, Window};
use project::tempo::TempoMap;
use project::PPQ;
use serde_json::json;

/// A press on a tension point: which (its place in the plan's energy marks), where it began, and where it is now.
pub struct PlanDrag { i: usize, x0: f32, y0: f32, level0: f64, bar0: i64, moved: bool, bar: i64, level: f64 }
/// A press that selects bars: the first bars it took, and where the pointer began.
pub struct PlanSelecting { a: i64, b: i64, x0: f32, moved: bool }

/// The row's state on the timeline.
pub struct PlanState {
    /// This person's choice to show it (prefs `planRow`).
    pub choice: Option<bool>,
    /// Whether the row shows now, and the tempo track's height above it (set at each render).
    pub on: bool,
    pub tempo_h: f32,
    /// The picture track's height above the tempo track (0 without a picture).
    pub pic_h: f32,
    drag: Option<PlanDrag>,
    selecting: Option<PlanSelecting>,
    /// The selected bars (1-based, inclusive).
    pub sel: Option<(i64, i64)>,
    hover: Option<usize>,
    /// Where the project stood when the heard reading first showed here (so it hides at the next edit).
    heard_base: std::cell::RefCell<Option<(f64, String)>>,
    /// A once-a-second repaint is running for the working glow.
    ticking: bool,
}
impl PlanState {
    /// A point or a bar selection is being dragged.
    pub(super) fn drag_or_sel(&self) -> bool { self.drag.is_some() || self.selecting.is_some() }
}
impl super::Timeline {
    /// Esc while dragging a point or selecting bars: the point stays, the bars being selected go.
    pub(super) fn plan_cancel(&mut self) {
        if self.plan.selecting.take().is_some() { self.plan.sel = None; }
        self.plan.drag = None;
    }
}
impl Default for PlanState {
    fn default() -> Self { PlanState { choice: crate::prefs::get_bool("planRow"), on: false, tempo_h: 0.0, pic_h: 0.0, drag: None, selecting: None, sel: None, hover: None, heard_base: Default::default(), ticking: false } }
}

/// The row as the painter draws it (ticks; `y` is how far under the ruler it starts).
#[derive(Clone, Debug, Default)]
pub struct PlanOv {
    pub y: f32,
    /// The project's key, when it has one.
    pub key: Option<String>,
    pub phrase_ticks: Vec<f64>,
    pub locks: Vec<(f64, f64)>,
    pub sel: Option<(f64, f64)>,
    /// The tension line's corners (tick, level 0-10).
    pub line: Vec<(f64, f64)>,
    /// (tick, level, under the pointer, being dragged)
    pub pts: Vec<(f64, f64, bool, bool)>,
    /// (start, end, name, vibe words)
    pub sections: Vec<(f64, f64, String, String)>,
    /// (tick, words, the mix missed it when Claude last checked)
    pub marks: Vec<(f64, String, bool)>,
    /// What the mix did when an agent last checked, as the tension line's steps (empty once the project changed).
    pub heard: Vec<(f64, f64)>,
    /// Asks Claude is working on: a glow over their bars.
    pub work: Vec<PlanWork>,
}
/// Claude working on an ask about bars: its bars, where the edit lands (a tick, while playing) and the label.
#[derive(Clone, Debug, PartialEq)]
pub struct PlanWork { pub s: f64, pub e: f64, pub land: Option<f64>, pub label: String }
fn now_ms() -> f64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |t| t.as_millis() as f64) }

/// What a typed field in the row sets.
#[derive(Clone)]
enum Ask { Vibe(String), Mark(i64) }

fn bar_of(m: &TempoMap, tick: f64) -> i64 { (m.bar_at(tick.max(0.0)) + 1e-9).floor() as i64 + 1 }
fn tick_of(m: &TempoMap, bar: i64) -> f64 { m.tick_of_bar((bar - 1) as f64) }

impl Timeline {
    fn plan_song<'a>(&self, cx: &'a gpui::App) -> Option<&'a project::Song> { Some(&self.doc.as_ref()?.read(cx).song) }
    fn plan_data(&self, cx: &gpui::App) -> pr::Plan { pr::read(self.plan_song(cx).and_then(|s| s.score_plan.as_ref())) }
    /// Whether the row shows: the person's choice, else when the project has a plan.
    pub(super) fn plan_shown(&self, cx: &gpui::App) -> bool {
        self.plan_song(cx).is_some_and(|s| s.tempo.is_some() && pr::shown(self.plan.choice, s.score_plan.is_some()))
    }
    /// View › Show or Hide Plan.
    pub(super) fn toggle_plan(&mut self, cx: &mut Context<Self>) {
        let on = !self.plan_shown(cx);
        self.plan.choice = Some(on);
        crate::prefs::set("planRow", serde_json::Value::Bool(on));
        if !on { self.plan.sel = None; self.plan.drag = None; }
        cx.notify();
    }
    fn plan_top(&self) -> f32 { RULER_H + self.plan.pic_h + self.plan.tempo_h }
    /// The row: under the ruler and the tempo track.
    pub(super) fn in_plan(&self, y: f32) -> bool { self.plan.on && (self.plan_top()..self.plan_top() + pr::H).contains(&y) }

    fn x_of(&self, t: f64) -> f32 { self.view.lanes_x() + ((t / PPQ - self.view.x_beats) * self.view.ppb) as f32 }
    fn plan_tick(&self, x: f32) -> f64 { (self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb).max(0.0) * PPQ }
    /// The section starts as bars.
    fn plan_starts(m: &TempoMap, song: &project::Song) -> Vec<i64> {
        let mut v: Vec<i64> = song.markers.iter().map(|k| bar_of(m, k.tick)).collect();
        v.sort();
        v
    }
    /// The song's last bar: the clips' end, or the plan's last point or mark.
    fn plan_song_bar(&self, m: &TempoMap, p: &pr::Plan) -> i64 {
        let end = self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start_beats + c.len_beats).fold(0.0, f64::max) * PPQ;
        1.max(if end > 0.0 { bar_of(m, end - 1.0) } else { 0 }).max(p.energy.iter().map(|e| e.to.unwrap_or(e.from)).max().unwrap_or(0)).max(p.marks.iter().map(|k| k.0).max().unwrap_or(0))
    }
    /// The last bar to draw: past the clips, the plan's points and marks, and a phrase or two beyond.
    fn plan_last_bar(&self, m: &TempoMap, song: &project::Song, p: &pr::Plan) -> i64 {
        let end = self.data.project.tracks.iter().flat_map(|t| t.clips.iter()).map(|c| c.start_beats + c.len_beats).fold(0.0, f64::max) * PPQ;
        let bars = bar_of(m, end).max(p.energy.iter().map(|e| e.to.unwrap_or(e.from)).max().unwrap_or(0)).max(p.marks.iter().map(|k| k.0).max().unwrap_or(0))
            .max(p.locks.iter().map(|l| l.1).max().unwrap_or(0)).max(p.phrase);
        pr::phrase_ceil(bars + 1, &Self::plan_starts(m, song), p.phrase) + p.phrase - 1
    }
    /// The tension points: the energy marks that have a level of their own, with their place in the list.
    fn plan_points(p: &pr::Plan) -> Vec<(usize, Energy)> { p.energy.iter().copied().enumerate().filter(|(_, e)| matches!(e.level, Level::Num(_))).collect() }
    fn plan_shown_energy(&self, p: &pr::Plan) -> Vec<Energy> {
        let Some(g) = self.plan.drag.as_ref().filter(|g| g.moved) else { return p.energy.clone() };
        let mut v: Vec<Energy> = p.energy.iter().enumerate().map(|(i, e)| if i == g.i { Energy { from: g.bar, level: Level::Num(g.level), ..*e } } else { *e }).collect();
        v.sort_by_key(|e| e.from);
        v
    }

    /// The row for the overlay (None while hidden).
    pub(super) fn plan_ov(&self, cx: &gpui::App) -> Option<PlanOv> {
        if !self.plan.on { return None; }
        let song = self.plan_song(cx)?;
        let m = song.tempo.as_ref()?;
        let p = self.plan_data(cx);
        let n = self.plan_song_bar(m, &p);
        let shown = self.plan_shown_energy(&p);
        let levels = pr::energy_bars(&shown, n as usize);
        let starts = Self::plan_starts(m, song);
        let shown_plan = pr::Plan { energy: shown.clone(), ..p.clone() };
        let mut sections: Vec<(f64, f64, String, String)> = vec![];
        let mut marks_sorted: Vec<_> = song.markers.iter().collect();
        marks_sorted.sort_by(|a, b| a.tick.total_cmp(&b.tick));
        for (i, k) in marks_sorted.iter().enumerate() {
            let end = marks_sorted.get(i + 1).map_or_else(|| tick_of(m, n + 1), |x| x.tick);
            sections.push((k.tick, end, k.name.clone(), p.vibes.get(&k.id).cloned().unwrap_or_default()));
        }
        let drag_i = self.plan.drag.as_ref().filter(|g| g.moved).map(|g| g.i);
        // The points of the (dragged) list: its index in `shown` is the dragged one's, once sorted.
        let pts = Self::plan_points(&shown_plan).into_iter().map(|(i, e)| {
            let Level::Num(l) = e.level else { unreachable!() };
            let dragged = drag_i.is_some() && self.plan.drag.as_ref().is_some_and(|g| e.from == g.bar && l == g.level);
            (tick_of(m, e.from), l, self.plan.hover == Some(i), dragged)
        }).collect();
        let last = self.plan_last_bar(m, song, &p);
        // What `togeda check` heard shows only until the next edit of the project.
        let fresh = p.heard.as_ref().is_some_and(|h| pr::heard_fresh(&mut self.plan.heard_base.borrow_mut(), h.at, &self.doc_stamp(cx)));
        if p.heard.is_none() { *self.plan.heard_base.borrow_mut() = None; }
        let heard = p.heard.as_ref().filter(|_| fresh);
        Some(PlanOv {
            y: self.plan.pic_h + self.plan.tempo_h,
            key: song.scale.as_ref().map(|s| pr::scale_name(s.root, &s.mode)),
            phrase_ticks: (1..=last).filter(|&b| pr::phrase_floor(b, &starts, p.phrase) == b).map(|b| tick_of(m, b)).collect(),
            locks: p.locks.iter().map(|&(f, t)| (tick_of(m, f), tick_of(m, t + 1))).collect(),
            sel: self.plan.sel.map(|(a, b)| (tick_of(m, a), tick_of(m, b + 1))),
            line: if shown.is_empty() { vec![] } else { pr::line(&levels, |b| tick_of(m, b)) },
            pts,
            sections,
            marks: p.marks.iter().map(|(b, t)| (tick_of(m, *b), t.clone(), pr::missed(heard, *b))).collect(),
            heard: heard.map_or_else(Vec::new, |h| pr::heard_line(h, |b| tick_of(m, b))),
            work: self.plan_work(m, &p, now_ms(), cx),
        })
    }

    /// Where the project stands, as one string: it changes at every edit.
    fn doc_stamp(&self, cx: &gpui::App) -> String {
        self.doc.as_ref().map_or_else(String::new, |d| format!("{:?}", d.read(cx).edit.ed.doc.state_frontiers()))
    }
    /// The asks Claude is working on, as glows: where the edit lands while playing is the next bar line after the 25 s
    /// estimate (planEdit.ts `work`).
    fn plan_work(&self, m: &TempoMap, p: &pr::Plan, now: f64, cx: &gpui::App) -> Vec<PlanWork> {
        let Some(doc) = self.doc.as_ref() else { return vec![] };
        let song = &doc.read(cx).song;
        let starts = Self::plan_starts(m, song);
        doc.read(cx).plan_asks_working(now).into_iter().map(|a| {
            let secs = ((now - a.at) / 1000.0).round() as i64;
            let left = (pr::ASK_S - secs).max(1) as f64;
            let land = self.want_playing.then(|| {
                let at = self.view.playhead * PPQ;
                let (n, d) = m.sig_at(at);
                let bps = m.bpm_at(at) / 60.0 / (n as f64 * 4.0 / d as f64);
                tick_of(m, pr::phrase_ceil(bar_of(m, at) + (left * bps).ceil() as i64 + 1, &starts, p.phrase))
            });
            PlanWork { s: a.s, e: a.e, land, label: pr::work_label(secs, land.map(|t| bar_of(m, t))) }
        }).collect()
    }
    /// While an ask is being worked on, the row repaints once a second (its timer and landing estimate move).
    pub(super) fn plan_keep_ticking(&mut self, cx: &mut Context<Self>) {
        let busy = self.plan.on && self.doc.as_ref().is_some_and(|d| !d.read(cx).plan_asks_working(now_ms()).is_empty());
        if !busy || self.plan.ticking { return; }
        self.plan.ticking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_secs(1)).await;
                let Ok(more) = this.update(cx, |t, cx| {
                    let more = t.doc.as_ref().is_some_and(|d| !d.read(cx).plan_asks_working(now_ms()).is_empty());
                    if more { cx.notify(); } else { t.plan.ticking = false; cx.notify(); }
                    more
                }) else { return };
                if !more { return; }
            }
        }).detach();
    }

    // ---------- Pointer ----------

    /// The point under (x, y), as an index into the plan's energy marks.
    fn plan_point_at(&self, m: &TempoMap, p: &pr::Plan, x: f32, y: f32) -> Option<usize> {
        let top = self.plan_top();
        let pts = Self::plan_points(p);
        let at = pr::nearest(pts.iter().map(|(_, e)| { let Level::Num(l) = e.level else { unreachable!() }; (self.x_of(tick_of(m, e.from)), top + pr::level_y(l)) }), x, y)?;
        Some(pts[at].0)
    }
    /// The mark whose pin is under x.
    fn plan_pin_at(&self, m: &TempoMap, p: &pr::Plan, x: f32) -> Option<(i64, String)> {
        p.marks.iter().find(|(b, _)| { let px = self.x_of(tick_of(m, *b)); x >= px - 3.0 && x <= px + pr::PIN + 3.0 }).cloned()
    }
    fn plan_mark_at(p: &pr::Plan, bar: i64, floor: i64) -> Option<(i64, String)> { p.marks.iter().find(|(b, _)| *b == floor || *b == bar).cloned() }
    fn plan_section_at(song: &project::Song, tick: f64) -> Option<(String, String)> {
        song.markers.iter().filter(|k| k.tick <= tick).max_by(|a, b| a.tick.total_cmp(&b.tick)).map(|k| (k.id.clone(), k.name.clone()))
    }

    /// A press in the row's lanes (canvas x, y).
    pub(super) fn plan_down(&mut self, x: f32, y: f32, shift: bool, alt: bool, clicks: usize, window: &mut Window, cx: &mut Context<Self>) {
        if x < self.view.lanes_x() { return; }
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return };
        let Some(m) = song.tempo.clone() else { return };
        let p = self.plan_data(cx);
        let (tick, ly) = (self.plan_tick(x), y - self.plan_top());
        let (bar, z) = (bar_of(&m, tick), pr::zone(ly));
        let starts = Self::plan_starts(&m, &song);
        let floor = |b: i64| pr::phrase_floor(b, &starts, p.phrase);
        if clicks >= 2 {
            self.plan.drag = None;
            match z {
                Zone::Secs => match Self::plan_section_at(&song, tick) {
                    Some((id, name)) => self.plan_ask(Ask::Vibe(id), &name, tick, window, cx),
                    None => self.status("Add a section (a marker) first: its vibe words go on it."),
                },
                Zone::Marks => { let at = if shift { bar } else { floor(bar) }; self.plan_ask(Ask::Mark(at), "", tick, window, cx) }
                Zone::Line => {
                    if let Some(i) = self.plan_point_at(&m, &p, x, y) { self.plan_remove_point(i, cx); return; }
                    let at = floor(bar);
                    let lv = pr::half(pr::level_at(ly));
                    let mut es: Vec<Energy> = p.energy.iter().copied().filter(|e| e.from != at).collect();
                    es.push(Energy { from: at, to: None, level: Level::Num(lv) });
                    self.plan_put("Add Plan Point", cx, move |q| pr::put_energy(q, &es));
                }
            }
            return;
        }
        let point = (z == Zone::Line).then(|| self.plan_point_at(&m, &p, x, y)).flatten();
        if let Some(i) = point {
            if alt { self.plan_remove_point(i, cx); return; }
            let e = p.energy[i];
            let Level::Num(l) = e.level else { return };
            self.plan.drag = Some(PlanDrag { i, x0: x, y0: y, level0: l, bar0: e.from, moved: false, bar: e.from, level: l });
            self.plan.sel = None;
            cx.notify();
            return;
        }
        if !shift && z == Zone::Marks {
            if let Some((b, _)) = self.plan_pin_at(&m, &p, x) { self.plan_ask(Ask::Mark(b), "", tick, window, cx); return; }
        }
        // Anything else selects bars, on phrase lines (Shift: any bar).
        let (a, b) = if shift { (bar, bar) } else { (floor(bar), pr::phrase_ceil(bar + 1, &starts, p.phrase) - 1) };
        self.plan.selecting = Some(PlanSelecting { a, b, x0: x, moved: false });
        self.plan.sel = Some((a, b));
        cx.notify();
    }
    /// A drag of a point or of the bar selection.
    pub(super) fn plan_move(&mut self, x: f32, y: f32, shift: bool, cx: &mut Context<Self>) {
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return };
        let Some(m) = song.tempo.clone() else { return };
        let p = self.plan_data(cx);
        let tick = self.plan_tick(x);
        let starts = Self::plan_starts(&m, &song);
        let floor = |b: i64| pr::phrase_floor(b, &starts, p.phrase);
        if let Some(g) = self.plan.drag.as_mut() {
            if !g.moved && (x - g.x0).hypot(y - g.y0) < 3.0 { return; }
            g.moved = true;
            let prev = if g.i > 0 { p.energy[g.i - 1].from } else { 0 };
            let next = p.energy.get(g.i + 1).map(|e| e.from);
            let under = bar_of(&m, tick);
            let (bar, level) = pr::dragged(g.bar0, if shift { under } else { floor(under) }, x - g.x0, g.level0, g.y0 - y, shift, prev, next);
            (g.bar, g.level) = (bar, level);
            crate::info::canvas(cx, &format!("Tension {} from bar {}", pr::fmt(level), bar));
            cx.notify();
            return;
        }
        if let Some(s) = self.plan.selecting.as_mut() {
            if !s.moved && (x - s.x0).abs() < 3.0 { return; }
            s.moved = true;
            let bar = bar_of(&m, tick);
            let (lo, hi) = (s.a.min(bar), s.b.max(bar));
            let sel = if shift { (lo, hi) } else { (floor(lo), pr::phrase_ceil(hi + 1, &starts, p.phrase) - 1) };
            self.plan.sel = Some(sel);
            crate::info::canvas(cx, &format!("Bars {}-{} selected: right-click to ask Claude about them or lock them", sel.0, sel.1));
            cx.notify();
        }
    }
    pub(super) fn plan_up(&mut self, cx: &mut Context<Self>) {
        self.plan.selecting = None;
        let Some(g) = self.plan.drag.take() else { return };
        if g.moved {
            let p = self.plan_data(cx);
            let es: Vec<Energy> = p.energy.iter().enumerate().map(|(i, e)| if i == g.i { Energy { from: g.bar, level: Level::Num(g.level), ..*e } } else { *e }).collect();
            self.plan_put("Move Plan Point", cx, move |q| pr::put_energy(q, &es));
        }
        cx.notify();
    }
    /// Delete with bars selected on the row clears the selection only (the plan stays).
    pub(super) fn plan_clear_sel(&mut self, cx: &mut Context<Self>) -> bool {
        if self.plan.sel.take().is_none() { return false; }
        cx.notify();
        true
    }
    /// The point under the pointer grows a little.
    pub(super) fn plan_hover_at(&mut self, x: f32, y: f32, cx: &mut Context<Self>) {
        let h = if self.in_plan(y) && x >= self.view.lanes_x() && pr::zone(y - self.plan_top()) == Zone::Line {
            self.plan_song(cx).and_then(|s| s.tempo.clone()).and_then(|m| self.plan_point_at(&m, &self.plan_data(cx), x, y))
        } else { None };
        if h != self.plan.hover { self.plan.hover = h; cx.notify(); }
    }

    // ---------- Edits ----------

    /// Changes the stored plan as one undo step; an emptied plan is removed.
    fn plan_put(&mut self, name: &str, cx: &mut Context<Self>, f: impl FnOnce(&mut serde_json::Map<String, serde_json::Value>)) {
        let stored = self.plan_song(cx).and_then(|s| s.score_plan.clone());
        let v = pr::edit(stored.as_ref(), f);
        self.write(name, cx, |e| e.set_meta("scorePlan", v.as_ref()));
        cx.notify();
    }
    fn plan_remove_point(&mut self, i: usize, cx: &mut Context<Self>) {
        let es: Vec<Energy> = self.plan_data(cx).energy.into_iter().enumerate().filter(|(j, _)| *j != i).map(|(_, e)| e).collect();
        self.plan_put("Delete Plan Point", cx, move |q| pr::put_energy(q, &es));
    }
    fn plan_lock(&mut self, from: i64, to: i64, on: bool, cx: &mut Context<Self>) {
        let ls = pr::set_lock(&self.plan_data(cx).locks, from, to, on);
        self.plan_put(if on { "Lock Bars from Claude" } else { "Unlock Bars for Claude" }, cx, move |q| pr::put_locks(q, &ls));
    }
    /// Words typed in a field over the row: a section's vibe words, or what changes at a bar.
    fn plan_ask(&mut self, ask: Ask, name: &str, tick: f64, window: &mut Window, cx: &mut Context<Self>) {
        let p = self.plan_data(cx);
        let (label, value, at) = match &ask {
            Ask::Vibe(id) => (format!("Vibe words for {name}: dark, dry · wide, bright"), p.vibes.get(id).cloned().unwrap_or_default(), tick),
            Ask::Mark(bar) => {
                let t = self.plan_song(cx).and_then(|s| s.tempo.as_ref().map(|m| tick_of(m, *bar))).unwrap_or(tick);
                (format!("What changes at bar {bar}: hats in, filter opens, kick out"), p.marks.iter().find(|k| k.0 == *bar).map(|k| k.1.clone()).unwrap_or_default(), t)
            }
        };
        let had = matches!(&ask, Ask::Mark(b) if p.marks.iter().any(|k| k.0 == *b));
        let f = cx.new(|cx| { let mut f = TextField::new(label, cx); f.inline(crate::kit::theme::T_XS, crate::kit::theme::H_CTL_XS, false); f.set_text(value, cx); f.select_whole(cx); f });
        self._subs.push(cx.subscribe(&f, move |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Submit(s) => {
                    this.naming = None;
                    let s = s.clone();
                    match &ask {
                        Ask::Vibe(id) => { let id = id.clone(); this.plan_put("Vibe Words", cx, move |q| pr::put_vibe(q, &id, &s)); }
                        // Empty words on a mark that was not there change nothing; on one that was, they remove it.
                        Ask::Mark(bar) => if had || !s.trim().is_empty() { let bar = *bar; this.plan_put(if s.trim().is_empty() { "Delete Plan Mark" } else { "Plan Mark" }, cx, move |q| pr::put_mark(q, bar, &s)); },
                    }
                }
                FieldEvent::Cancel => this.naming = None,
                FieldEvent::Changed(_) => return,
            }
            cx.notify();
        }));
        let x = self.x_of(at).max(self.view.lanes_x());
        let h = gpui::Focusable::focus_handle(f.read(cx), cx);
        window.focus(&h, cx);
        self.naming = Some(super::timeline_sections::Naming { x, y: self.plan_top() + 4.0, field: f });
        cx.notify();
    }

    // ---------- Menu and words ----------

    /// The row's right-click menu: the selected bars (or the phrase under the pointer), the point, mark or section there.
    pub(super) fn plan_items(&self, tick: f64, x: f32, y: f32, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(song) = self.doc.as_ref().map(|d| d.read(cx).song.clone()) else { return vec![] };
        let Some(m) = song.tempo.clone() else { return vec![] };
        let p = self.plan_data(cx);
        let me = cx.entity().downgrade();
        let run = |f: Box<dyn Fn(&mut Timeline, &mut Window, &mut Context<Timeline>)>| {
            let me = me.clone();
            move |w: &mut Window, cx: &mut gpui::App| { me.update(cx, |t, cx| { t.ctx_menu = None; f(t, w, cx); cx.notify(); }).ok(); }
        };
        let bar = bar_of(&m, tick);
        let starts = Self::plan_starts(&m, &song);
        let floor = pr::phrase_floor(bar, &starts, p.phrase);
        let s = self.plan.sel.filter(|s| bar >= s.0 && bar <= s.1).unwrap_or((floor, pr::phrase_ceil(bar + 1, &starts, p.phrase) - 1));
        let bars = format!("Bars {}-{}", s.0, s.1);
        let locked = !pr::locks_in(&p.locks, s.0, s.1).is_empty();
        let on_row = x >= self.view.lanes_x() && self.in_plan(y);
        let z = pr::zone(y - self.plan_top());
        let point = (on_row && z == Zone::Line).then(|| self.plan_point_at(&m, &p, x, y)).flatten();
        let mark = (on_row && z == Zone::Marks).then(|| Self::plan_mark_at(&p, bar, floor)).flatten();
        let sec = Self::plan_section_at(&song, tick);
        let doc = self.doc.clone();
        let (ts, te) = (tick_of(&m, s.0), tick_of(&m, s.1 + 1));
        let place = bars.clone();
        let mut items = vec![
            MenuItem::new(format!("Ask Claude about {bars}…"), move |_: &mut Window, cx: &mut gpui::App| {
                if let Some(doc) = &doc { doc.update(cx, |d, cx| d.compose(Draft { anchor: json!({ "k": "time", "s": ts.round(), "e": te.round(), "track": null }), place: place.clone(), ask: true, plan: true }, cx)); }
            }),
            if locked { MenuItem::new(format!("Unlock {bars} for Claude"), run(Box::new(move |t, _, cx| t.plan_lock(s.0, s.1, false, cx)))) }
            else { MenuItem::new(format!("Lock {bars} from Claude"), run(Box::new(move |t, _, cx| t.plan_lock(s.0, s.1, true, cx)))) },
            MenuItem::Divider,
        ];
        if let Some(i) = point {
            items.push(MenuItem::new("Delete Tension Point", run(Box::new(move |t, _, cx| t.plan_remove_point(i, cx)))));
        }
        match mark {
            Some((b, text)) => {
                items.push(MenuItem::new(format!("Edit “{text}”…"), run(Box::new(move |t, w, cx| t.plan_ask(Ask::Mark(b), "", tick, w, cx)))));
                items.push(MenuItem::new(format!("Delete “{text}”"), run(Box::new(move |t, _, cx| t.plan_put("Delete Plan Mark", cx, move |q| pr::put_mark(q, b, ""))))));
            }
            None => items.push(MenuItem::new(format!("Write What Changes at Bar {floor}…"), run(Box::new(move |t, w, cx| t.plan_ask(Ask::Mark(floor), "", tick, w, cx))))),
        }
        if let Some((id, name)) = sec {
            let label = format!("Vibe Words for {name}…");
            items.push(MenuItem::new(label, run(Box::new(move |t, w, cx| t.plan_ask(Ask::Vibe(id.clone()), &name, tick, w, cx)))));
        }
        items.extend([MenuItem::Divider, MenuItem::new("Hide Plan", run(Box::new(|t, _, cx| t.toggle_plan(cx))))]);
        items
    }
    /// The info bar's words over the row.
    pub(super) fn plan_words(&self, x: f32, y: f32, cx: &gpui::App) -> String {
        let Some(song) = self.plan_song(cx) else { return String::new() };
        let Some(m) = song.tempo.as_ref() else { return String::new() };
        if x < self.view.lanes_x() { return "Plan: your intent for the song in words, for Claude to write to · right-click for more".into(); }
        let p = self.plan_data(cx);
        let (tick, ly) = (self.plan_tick(x), y - self.plan_top());
        let bar = bar_of(m, tick);
        let starts = Self::plan_starts(m, song);
        let floor = pr::phrase_floor(bar, &starts, p.phrase);
        let locked = pr::locks_in(&p.locks, bar, bar).first().map_or(String::new(), |l| format!(" · bars {}-{} are locked from Claude", l.0, l.1));
        match pr::zone(ly) {
            Zone::Secs => match Self::plan_section_at(song, tick) {
                None => format!("Plan · sections are the project's markers: add one, then double-click here for its vibe words{locked}"),
                Some((id, name)) => format!("Plan · {name}{} · double-click to change its vibe words{locked}", p.vibes.get(&id).map_or(String::new(), |v| format!(": {v}"))),
            },
            Zone::Marks => match Self::plan_mark_at(&p, bar, floor) {
                Some((b, t)) => format!("Plan · bar {b}: \"{t}\" · double-click to change it{locked}"),
                None => format!("Plan · what changes at bar {floor}: double-click to write it (hats in, filter opens; Shift: this bar){locked}"),
            },
            Zone::Line => {
                let n = self.plan_last_bar(m, song, &p);
                let want = pr::energy_bars(&p.energy, n as usize).get(bar as usize - 1).copied().unwrap_or(f64::NAN);
                match self.plan_point_at(m, &p, x, y) {
                    Some(i) => {
                        let Level::Num(l) = p.energy[i].level else { return String::new() };
                        format!("Tension {} from bar {}: drag to change it (Shift: fine, or any bar) · double-click or Option-click: remove it{locked}", pr::fmt(l), p.energy[i].from)
                    }
                    None => {
                        let lv = if want.is_finite() { format!("Tension {} planned (0 calm, 10 intense)", pr::fmt(want)) } else { "No tension planned here".into() };
                        format!("Plan · bar {bar} · {lv} · double-click to add a point · drag across bars to select them, then right-click to ask Claude{locked}")
                    }
                }
            }
        }
    }
}

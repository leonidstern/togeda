//! Quantize Audio (Edit menu; parity M7, Pro Tools' Beat Detective; web quantize.ts, main.tsx quantPlan,
//! ui/QuantizeSheet.tsx): the hits in the selected time (or the selected clips' stretch), from one track or all of
//! them, moved onto the grid by cutting the audio at each hit (the same cuts on every track, so a kit stays in
//! phase) or by warp markers. While the panel is open the timeline shows a yellow line at each hit and a dark one
//! where it goes; a click on a yellow line takes that hit out, an Option-click puts one in. One Undo step.
use super::timeline_float::small;
use super::Timeline;
use crate::edit;
use crate::kit::{theme, Checkbox, FieldEvent, Push, Seg, Select, TextField, Tone};
use gpui::{AnyElement, Context, Entity, Subscription, div, prelude::*, px};
use project::edit::cutting::{self, PRE_HIT, RATE};
use project::edit::quantize::{self, Method, Move, Settings};
use project::PPQ;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

const PANEL_W: f32 = crate::kit::theme::P_PANEL_LG;
const LABEL_W: f32 = crate::kit::theme::P_LABEL_LG;
const PCT_W: f32 = crate::kit::theme::P_NUM;
const SELECT_W: f32 = 180.0; // "1/16 Triplet", a track's name
const PREF: &str = "quantize";
/// Grid steps in ticks and their names (the web sheet's GRIDS).
const GRIDS: [(f64, &str); 6] = [(PPQ, "1/4"), (PPQ / 2.0, "1/8"), (PPQ / 4.0, "1/16"), (PPQ / 8.0, "1/32"), (PPQ / 3.0, "1/8 Triplet"), (PPQ / 6.0, "1/16 Triplet")];

/// The percent fields and the crossfade, in this order.
#[derive(Clone, Copy, PartialEq)]
enum F { Strength, Swing, Sensitivity, Xfade }
const FIELDS: [F; 4] = [F::Strength, F::Swing, F::Sensitivity, F::Xfade];
fn get(v: &Settings, f: F) -> f64 { match f { F::Strength => v.strength * 100.0, F::Swing => v.swing * 100.0, F::Sensitivity => v.sensitivity * 100.0, F::Xfade => v.xfade_ms } }
fn put(v: &mut Settings, f: F, x: f64) {
    match f {
        F::Strength => v.strength = (x / 100.0).clamp(0.0, 1.0),
        F::Swing => v.swing = (x / 100.0).clamp(0.0, 1.0),
        F::Sensitivity => v.sensitivity = (x / 100.0).clamp(0.0, 1.0),
        F::Xfade => v.xfade_ms = x.clamp(0.0, 50.0),
    }
}
fn text(x: f64) -> String { format!("{:.0}", x.round()) }

/// The settings Quantize Audio last used on this computer (Separate at Transients takes its sensitivity too).
pub fn last() -> Settings { crate::prefs::get(PREF).and_then(|j| serde_json::from_value(j).ok()).unwrap_or_default() }

/// The open panel.
pub struct Quant {
    v: Settings,
    fields: Vec<(F, Entity<TextField>)>,
    /// Hits fixed by hand (Beat Detective's Edit), kept while the target stays the same.
    add: Vec<f64>,
    remove: Vec<f64>,
    key: String,
    error: Option<String>,
    /// Each file's onsets, levels and length from the app; files asked and not back yet.
    found: HashMap<String, Arc<(Vec<f64>, Vec<f32>, f64)>>,
    asked: HashSet<String>,
    _subs: Vec<Subscription>,
}

/// What Quantize Audio works on, and what it would do.
pub struct Plan { pub tracks: Vec<String>, pub s: f64, pub e: f64, pub points: Vec<f64>, pub moves: Vec<Move>, pub waiting: Option<String> }

impl Timeline {
    /// Edit › Quantize Audio…: opens the panel (again: closes it). One floating panel at a time.
    pub(super) fn quantize_audio(&mut self, cx: &mut Context<Self>) {
        if self.quant.is_some() { return self.quant_close(cx); }
        if self.quant_target(cx).is_none() { *self.shared.status.lock().unwrap() = "Select a range of time on the tracks to quantize, or their clips.".into(); return; }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.to_midi.is_some() { self.to_midi_close(cx); }
        self.process_hide(cx); // one floating tool at a time: Render with Plug-in's panel goes (its pick stays)
        let mut v = last();
        if !GRIDS.iter().any(|g| g.0 == v.grid) { v.grid = PPQ / 4.0; }
        let fields: Vec<(F, Entity<TextField>)> = FIELDS.iter().map(|&f| (f, cx.new(|cx| { let mut t = TextField::number(cx); t.set_text(text(get(&v, f)), cx); t }))).collect();
        let subs = fields.iter().map(|(f, e)| { let f = *f; cx.subscribe(e, move |t: &mut Self, e, ev: &FieldEvent, cx| {
            let Some(q) = t.quant.as_mut() else { return };
            match ev {
                FieldEvent::Changed(x) => if let Ok(x) = x.trim().trim_end_matches('%').parse::<f64>() { put(&mut q.v, f, x) },
                FieldEvent::Submit(_) | FieldEvent::Cancel => { let s = text(get(&q.v, f)); e.update(cx, |e, cx| e.set_text(s, cx)); }
            }
            q.error = None;
            cx.notify();
        }) }).collect();
        self.quant = Some(Quant { v, fields, add: vec![], remove: vec![], key: String::new(), error: None, found: HashMap::new(), asked: HashSet::new(), _subs: subs });
        cx.notify();
    }
    pub(super) fn quant_close(&mut self, cx: &mut Context<Self>) { self.quant = None; cx.notify(); }

    /// The selected time (its tracks), or the selected audio clips' tracks from the first one's start to the last
    /// one's end.
    fn quant_target(&self, cx: &gpui::App) -> Option<(Vec<String>, f64, f64)> {
        if let Some(r) = self.range(cx).filter(|r| r.e > r.s && !r.tracks.is_empty()) { return Some((r.tracks, r.s, r.e)); }
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let sel: Vec<_> = song.clips.iter().filter(|c| self.sel.contains(&c.id) && c.lane.is_none() && c.blob.is_some() && c.notes.is_none()).collect();
        if sel.is_empty() { return None; }
        let mut tracks: Vec<String> = vec![];
        for c in &sel { if !tracks.contains(&c.span.t) { tracks.push(c.span.t.clone()); } }
        Some((tracks, sel.iter().map(|c| c.span.s).fold(f64::INFINITY, f64::min), sel.iter().map(|c| c.end_tick).fold(f64::NEG_INFINITY, f64::max)))
    }

    /// The hits, cuts and moves the settings make on the target; files whose hits aren't here yet are asked of the app.
    pub(super) fn quant_plan(&mut self, cx: &mut Context<Self>) -> Option<Plan> {
        let (tracks, s, e) = self.quant_target(cx)?;
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let key = format!("{}:{s}:{e}", tracks.join(","));
        let q = self.quant.as_mut()?;
        if key != q.key { q.key = key; q.add.clear(); q.remove.clear(); }
        let hits = cutting::hits_in(&song, &tracks, s, e, |h| q.found.get(h).map(|a| (a.0.as_slice(), a.1.as_slice())));
        let (hits, waiting) = match hits { Ok(h) => (h, None), Err(name) => (vec![], Some(name)) };
        if waiting.is_some() {
            let want: Vec<String> = song.clips.iter()
                .filter(|c| tracks.contains(&c.span.t) && c.lane.is_none() && c.end_tick > s && c.span.s < e)
                .filter_map(|c| c.blob.clone()).filter(|h| !q.found.contains_key(h) && !q.asked.contains(h))
                .collect::<HashSet<_>>().into_iter().collect();
            if !want.is_empty() {
                if let Some(live) = self.live() {
                    if let Some(q) = self.quant.as_mut() { q.asked.extend(want.iter().cloned()); }
                    cx.spawn(async move |this, cx| {
                        let got = live.analysis(want.clone()).await;
                        let _ = this.update(cx, |t, cx| {
                            let Some(q) = t.quant.as_mut() else { return };
                            for h in &want { q.asked.remove(h); }
                            match got { Ok(m) => q.found.extend(m), Err(e) => q.error = Some(format!("Can't find the hits: {e}")) }
                            cx.notify();
                        });
                    }).detach();
                }
            }
        }
        let q = self.quant.as_ref()?;
        let v = &q.v;
        let merge = cutting::ticks_for(&song, s, RATE * 0.03).max(v.grid / 2.0);
        let lead = v.lead.as_deref().filter(|l| tracks.iter().any(|t| t == l));
        let found = cutting::cuts(&hits, lead, v.sensitivity, merge, s, e);
        let add: Vec<f64> = q.add.iter().copied().filter(|t| *t > s && *t < e).collect();
        let points = cutting::edit_hits(found, &add, &q.remove, 1.0);
        let moves = quantize::moves(&points, |t| quantize::bar_start(&song, t), v);
        Some(Plan { tracks, s, e, points, moves, waiting })
    }

    /// The preview: the rows of its tracks, and each cut with where it goes (beats).
    pub(super) fn quant_ov(&mut self, cx: &mut Context<Self>) -> Option<(Vec<usize>, Vec<(f64, f64)>)> {
        self.quant.as_ref()?;
        let p = self.quant_plan(cx)?;
        let rows = self.data.project.tracks.iter().enumerate().filter(|(_, t)| p.tracks.contains(&t.id)).map(|(i, _)| i).collect();
        Some((rows, p.moves.iter().map(|m| (m.from / PPQ, m.to / PPQ)).collect()))
    }

    /// A press on the preview (canvas x, y): a yellow line within 4 px is taken out, Option adds a hit at the
    /// (snapped) pointer. True when it did.
    pub(super) fn quant_click(&mut self, x: f32, y: f32, alt: bool, cx: &mut Context<Self>) -> bool {
        if self.quant.is_none() || x < self.view.lanes_x() || y < self.view.top() { return false; }
        let Some(row) = self.data.rows.track_at(y - self.view.top() + self.view.y_px) else { return false };
        let Some(track) = self.data.project.tracks.get(row).map(|t| t.id.clone()) else { return false };
        let Some(p) = self.quant_plan(cx) else { return false };
        let beat = self.view.x_beats + (x - self.view.lanes_x()) as f64 / self.view.ppb;
        let tick = beat * PPQ;
        if !p.tracks.contains(&track) || tick <= p.s || tick >= p.e { return false; }
        let near = p.moves.iter().map(|m| m.from).filter(|f| ((f - tick) / PPQ * self.view.ppb).abs() <= 4.0)
            .min_by(|a, b| (a - tick).abs().total_cmp(&(b - tick).abs()));
        let step = self.grid_step();
        let Some(q) = self.quant.as_mut() else { return false };
        if alt { q.add.push(edit::snap(beat, step) * PPQ); }
        else if let Some(at) = near {
            if q.add.iter().any(|t| (t - at).abs() <= 1.0) { q.add.retain(|t| (t - at).abs() > 1.0); } else { q.remove.push(at); }
        } else { return false; }
        cx.notify();
        true
    }

    fn quant_keep(&mut self) {
        if let Some(q) = &self.quant { if let Ok(j) = serde_json::to_value(&q.v) { crate::prefs::set(PREF, j); } }
    }
    fn quant_fail(&mut self, m: impl Into<String>, cx: &mut Context<Self>) { if let Some(q) = self.quant.as_mut() { q.error = Some(m.into()); } cx.notify(); }

    /// Apply: the hits moved by slices or warp markers, one Undo step.
    fn quant_apply(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.quant_plan(cx) else { return self.quant_fail("Select a range of time, or clips, to quantize.", cx) };
        if let Some(w) = &p.waiting { return self.quant_fail(format!("Still finding the hits in “{w}”. Try again in a moment."), cx); }
        if p.moves.is_empty() { return self.quant_fail("No hits found here. Turn up Sensitivity, or pick another track to find the hits in.", cx); }
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let Some(q) = self.quant.as_ref() else { return };
        let v = q.v.clone();
        let frames: HashMap<String, f64> = q.found.iter().map(|(h, a)| (h.clone(), a.2)).collect();
        let (tracks, s, e, mv) = (p.tracks.clone(), p.s, p.e, p.moves.clone());
        self.write("Quantize Audio", cx, move |ed| match v.method {
            Method::Warp => ed.pin_hits(&tracks, s, e, &mv, |h| frames.get(h).copied().filter(|f| *f > 0.0)),
            Method::Slices => {
                // Each cut a little ahead of its hit, so no attack is cut into; the piece still moves by the hit's distance.
                let pre = cutting::ticks_for(&song, s, RATE * 0.002);
                let at: Vec<Move> = mv.iter().map(|m| Move { from: m.from - pre, to: m.to - pre }).collect();
                ed.slice_audio(&tracks, s, e, &at, v.fill, (v.xfade_ms / 1000.0 * RATE).round());
            }
        });
        let n = p.moves.iter().filter(|m| m.to != m.from).count();
        self.quant_keep();
        self.quant = None;
        self.sel.replace(vec![]);
        self.share_sel(cx);
        *self.shared.status.lock().unwrap() = format!("Quantized {n} hit{} on {} track{}", if n == 1 { "" } else { "s" }, p.tracks.len(), if p.tracks.len() == 1 { "" } else { "s" });
        cx.notify();
    }

    /// Separate: the same hits cut on every track, nothing moved (Beat Detective's Separate).
    fn quant_separate(&mut self, cx: &mut Context<Self>) {
        let Some(p) = self.quant_plan(cx) else { return self.quant_fail("Select a range of time, or clips, to separate.", cx) };
        if let Some(w) = &p.waiting { return self.quant_fail(format!("Still finding the hits in “{w}”. Try again in a moment."), cx); }
        if p.points.is_empty() { return self.quant_fail("No hits found here. Turn up Sensitivity, or pick another track to find the hits in.", cx); }
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let pre = cutting::ticks_for(&song, p.s, PRE_HIT);
        let at: Vec<f64> = p.points.iter().map(|t| t - pre).collect();
        let clips: Vec<_> = song.clips.iter().filter(|c| c.lane.is_none() && c.blob.is_some() && c.notes.is_none() && !c.lock && p.tracks.contains(&c.span.t)).cloned().collect();
        let pieces = cutting::pieces_at(&song, clips.iter().map(|c| &**c), |_| at.clone(), Some((p.s, p.e)));
        if pieces.is_empty() { return self.quant_fail("The hits are too close to the clips' edges to cut.", cx); }
        let ids = self.write("Separate Clip at Transients", cx, |e| e.cut_into(&pieces)).unwrap_or_default();
        self.quant_keep();
        self.quant = None;
        self.sel.replace(ids);
        self.share_sel(cx);
        cx.notify();
    }

    /// The panel (timeline_float.rs).
    pub(super) fn quant_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        self.quant.as_ref()?;
        let p = self.quant_plan(cx);
        let song = self.doc.as_ref()?.read(cx).song.clone();
        let q = self.quant.as_ref()?;
        let v = q.v.clone();
        let names: Vec<(String, String)> = p.as_ref().map(|p| p.tracks.iter()
            .map(|t| (t.clone(), song.tracks.iter().find(|x| &x.id == t).map_or("Track".into(), |x| x.name.clone()))).collect()).unwrap_or_default();
        let at = |t: f64| song.tempo.as_ref().map_or_else(|| format!("{:.0}", t / PPQ), |m| crate::timefmt::pos(m, t));
        let what = match (&p, names.len()) {
            (Some(p), 1) => format!("{}, {} to {}.", names[0].1, at(p.s), at(p.e)),
            (Some(p), n) => format!("{n} tracks, {} to {}.", at(p.s), at(p.e)),
            (None, _) => "Select a range of time, or clips.".into(),
        };
        let count = match &p {
            Some(p) if p.waiting.is_some() => if self.live().is_some() { format!("Finding the hits in “{}”…", p.waiting.as_deref().unwrap_or("")) } else { crate::panels::audio::needs_engine("Quantize Audio") },
            Some(p) if p.moves.is_empty() => "No hits found with these settings.".into(),
            Some(p) => { let k = p.moves.iter().filter(|m| m.to != m.from).count(); format!("{} hit{} found, {k} to move.", p.moves.len(), if p.moves.len() == 1 { "" } else { "s" }) }
            None => String::new(),
        };
        let by_hand = [(!q.add.is_empty()).then(|| format!("{} added", q.add.len())), (!q.remove.is_empty()).then(|| format!("{} taken out", q.remove.len()))]
            .into_iter().flatten().collect::<Vec<_>>().join(", ");
        let field = |f: F| q.fields.iter().find(|x| x.0 == f).map(|x| x.1.clone()).unwrap();
        let label = |s: &str| div().w(px(LABEL_W)).flex_none().text_color(theme::c(theme::FG_2)).child(s.to_string());
        let row = || div().flex().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM));
        let pct = |f: F, on: bool| div().flex().items_center().gap(theme::sp(1.5)).when(!on, |d| d.opacity(theme::O_DISABLED))
            .child(div().w(px(PCT_W)).flex_none().child(field(f))).child(if f == F::Xfade { "ms" } else { "%" });
        let slices = v.method == Method::Slices;
        let mut lead = Select::new("quantize-lead", v.lead.clone().filter(|l| names.iter().any(|n| &n.0 == l)).unwrap_or_default())
            .option("", if names.len() == 1 { names[0].1.clone() } else { "All Tracks".into() }).width(SELECT_W);
        if names.len() > 1 { for (id, n) in &names { lead = lead.option(id.clone(), n.clone()); } }
        let me2 = cx.entity().downgrade();
        let lead = lead.on_change(move |id, _, cx| { let id = id.to_string(); me2.update(cx, |t, cx| if let Some(q) = t.quant.as_mut() { q.v.lead = (!id.is_empty()).then_some(id); cx.notify(); }).ok(); });
        let mut grid = Select::new("quantize-grid", text(v.grid)).width(SELECT_W);
        for (g, n) in GRIDS { grid = grid.option(text(g), n); }
        let me3 = cx.entity().downgrade();
        let grid = grid.on_change(move |id, _, cx| { let g: f64 = id.parse().unwrap_or(PPQ / 4.0); me3.update(cx, |t, cx| if let Some(q) = t.quant.as_mut() { q.v.grid = g; cx.notify(); }).ok(); });
        let me4 = cx.entity().downgrade();
        let method = Seg::new("quantize-method", if slices { "slices" } else { "warp" }).small().item("slices", "Slices").item("warp", "Warp Markers")
            .on_change(move |id, _, cx| { let w = id.as_ref() == "warp"; me4.update(cx, |t, cx| if let Some(q) = t.quant.as_mut() { q.v.method = if w { Method::Warp } else { Method::Slices }; cx.notify(); }).ok(); });
        let me5 = cx.entity().downgrade();
        let fill = Checkbox::new("quantize-fill", "Fill Gaps", slices && v.fill)
            .on_toggle(move |on, _, cx| { me5.update(cx, |t, cx| if let Some(q) = t.quant.as_mut() { if q.v.method == Method::Slices { q.v.fill = on; cx.notify(); } }).ok(); });
        let how = if slices {
            "Cuts every selected track at the same hits and moves the pieces onto the grid, so tracks recorded together stay in phase. Fill Gaps starts each piece earlier in its audio and crossfades the cut."
        } else { "Puts a warp marker at each hit on every selected track and moves it onto the grid. The clips stretch between the markers; nothing is cut." };
        let alt = if cfg!(target_os = "macos") { "Option" } else { "Alt" };
        let ready = p.as_ref().is_some_and(|p| p.waiting.is_none());
        let (m1, m2, m3, m4) = (cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade(), cx.entity().downgrade());
        let body = div().flex().flex_col().gap(theme::sp(2.))
            .child(small(what, theme::FG_2))
            .child(row().child(label("Method")).child(method))
            .child(row().child(label("Find Hits In")).child(lead))
            .child(row().child(label("Grid")).child(grid))
            .child(row().child(label("Strength")).child(pct(F::Strength, true)))
            .child(row().child(label("Swing")).child(pct(F::Swing, true)))
            .child(row().child(label("Sensitivity")).child(pct(F::Sensitivity, true)))
            .child(row().child(div().w(px(LABEL_W)).flex_none().when(!slices, |d| d.opacity(theme::O_DISABLED)).child(fill))
                .child(div().text_color(theme::c(theme::FG_2)).child("Crossfade")).child(pct(F::Xfade, slices && v.fill)))
            .child(small(format!("{how} On the timeline, yellow lines are the hits and dark lines where they go. Click a yellow line to take a hit out, {alt}-click to add one. Separate cuts at the hits and moves nothing."), theme::FG_2))
            .child(div().flex().items_center().gap(theme::sp(2.)).child(div().flex_1().min_w_0().child(count))
                .when(!by_hand.is_empty(), |d| d.child(div().text_color(theme::c(theme::FG_2)).child(format!("By hand: {by_hand}.")))
                    .child(Push::new("quantize-reset-hits", "Reset Hits").small().on_click(move |_, _, cx| {
                        m4.update(cx, |t, cx| if let Some(q) = t.quant.as_mut() { q.add.clear(); q.remove.clear(); cx.notify(); }).ok();
                    }))))
            .when_some(q.error.clone(), |d, e| d.child(div().text_color(theme::c(theme::DANGER)).child(e)))
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("quantize-cancel", "Cancel").on_click(move |_, _, cx| { m1.update(cx, |t, cx| t.quant_close(cx)).ok(); }))
                .child(Push::new("quantize-separate", "Separate").disabled(!ready).on_click(move |_, _, cx| { m2.update(cx, |t, cx| t.quant_separate(cx)).ok(); }))
                .child(Push::new("quantize-ok", "Apply").tone(Tone::Main).disabled(!ready).on_click(move |_, _, cx| { m3.update(cx, |t, cx| t.quant_apply(cx)).ok(); })));
        Some(self.float_panel("quantize-panel", "Quantize Audio", PANEL_W, room, |t, cx| t.quant_close(cx), body, cx))
    }
}

//! Fades… (Edit menu, Cmd+F; Pro Tools' Fades dialog; web ui/FadesSheet.tsx): a fade in, a fade out and crossfades for
//! the selected clips or the selected time. Each fade is on or off with a length in ms and a shape (Linear, Equal
//! Power, Fast Start, Slow Start); crossfades have a length, a place on the edit and a link. Presets are saved on this
//! computer (prefs "fadePresets", the web's shape) in one row: a button per preset loads it, Save Preset and Delete
//! Preset use the typed name. The logic is editor_core::fade_dialog. One "Fades" Undo step.
use super::timeline_float::small;
use super::Timeline;
use crate::fade_dialog::{self as fd, Preset, Settings};
use crate::kit::{theme, Checkbox, FieldEvent, Push, Select, TextField, Tone};
use gpui::{AnyElement, Bounds, Context, Entity, Pixels, PathBuilder, Subscription, Window, canvas, div, point, prelude::*, px};
use project::Shape;
use std::cell::RefCell;

const PANEL_W: f32 = crate::kit::theme::P_SHEET;
const LABEL_W: f32 = crate::kit::theme::P_LABEL_LG;
const MS_W: f32 = crate::kit::theme::P_NUM;
const SHAPE_W: f32 = 150.0;

thread_local! {
    /// The settings applied last: the next dialog starts from them (main.tsx lastFades).
    static LAST: RefCell<Option<Settings>> = const { RefCell::new(None) };
}

/// The open dialog.
pub struct Fades {
    v: Settings,
    /// Clips and edits it works on, and whether it is a range (for its words).
    clips: usize,
    edits: usize,
    range: bool,
    fin: Entity<TextField>,
    fout: Entity<TextField>,
    xf: Entity<TextField>,
    presets: Vec<Preset>,
    /// The preset name typed for Save Preset and Delete Preset.
    name: Entity<TextField>,
    error: String,
    _subs: Vec<Subscription>,
}

#[derive(Clone, Copy, PartialEq)]
enum Which { In, Out, Xf }

fn ms_text(ms: f64) -> String { format!("{:.0}", ms) }

impl Fades {
    fn ms_of(&mut self, w: Which) -> &mut f64 { match w { Which::In => &mut self.v.fin.ms, Which::Out => &mut self.v.fout.ms, Which::Xf => &mut self.v.xf.ms } }
    fn field(&self, w: Which) -> Entity<TextField> { match w { Which::In => self.fin.clone(), Which::Out => self.fout.clone(), Which::Xf => self.xf.clone() } }
}

/// A change to the settings from a control: `g` writes `s` into them.
type Set = fn(&mut Settings, &str);

impl Timeline {
    fn fade_targets<R>(&self, cx: &gpui::App, f: impl FnOnce(&project::Song, &fd::Targets) -> R) -> Option<R> {
        let song = self.song_now(cx)?;
        let range = self.range_tuple(cx);
        let r = range.as_ref().map(|(s, e, t)| (*s, *e, t.as_slice()));
        let t = fd::targets(&song, r, self.sel.ids());
        Some(f(&song, &t))
    }

    /// Edit › Fades…: opens the dialog for the selected clips or time (again: closes it).
    pub(super) fn fades_dialog(&mut self, cx: &mut Context<Self>) {
        if self.fades.is_some() { return self.fades_close(cx); }
        let last = LAST.with(|l| l.borrow().clone());
        let Some((v, clips, edits, range)) = self.fade_targets(cx, |song, t| (fd::start(song, t, last.as_ref()), t.clips.len(), t.edits.len(), t.range.is_some())) else { return };
        if clips == 0 { return self.status("Select clips, or a range of time, to fade."); }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.quant.is_some() { self.quant_close(cx); }
        if self.to_midi.is_some() { self.to_midi_close(cx); }
        if self.process_shown() { self.process_hide(cx); }
        let mk = |ms: f64, cx: &mut Context<Self>| cx.new(|cx| { let mut t = TextField::number(cx); t.scaled = Some(1.0); t.set_text(ms_text(ms), cx); t });
        let (fin, fout, xf) = (mk(v.fin.ms, cx), mk(v.fout.ms, cx), mk(v.xf.ms, cx));
        let subs = [(fin.clone(), Which::In), (fout.clone(), Which::Out), (xf.clone(), Which::Xf)].into_iter().map(|(e, w)| cx.subscribe(&e, move |t: &mut Self, e, ev: &FieldEvent, cx| {
            let Some(f) = t.fades.as_mut() else { return };
            let ms = f.ms_of(w);
            match ev {
                FieldEvent::Changed(x) => if let Ok(x) = x.trim().parse::<f64>() { *ms = x.clamp(0.0, 10_000.0); },
                FieldEvent::Submit(_) | FieldEvent::Cancel => { let s = ms_text(*ms); e.update(cx, |e, cx| e.set_text(s, cx)); }
            }
            cx.notify();
        })).collect();
        let name = cx.new(|cx| TextField::new("Preset name", cx));
        self.fades = Some(Fades { v, clips, edits, range, fin, fout, xf, presets: fd::presets(), name, error: String::new(), _subs: subs });
        cx.notify();
    }
    pub(super) fn fades_close(&mut self, cx: &mut Context<Self>) { self.fades = None; cx.notify(); }

    fn fades_apply(&mut self, cx: &mut Context<Self>) {
        let Some(v) = self.fades.as_ref().map(|f| f.v.clone()) else { return };
        let Some(r) = self.fade_targets(cx, |song, t| fd::apply(song, t, &v)) else { return };
        match r {
            Err(why) => { if let Some(f) = self.fades.as_mut() { f.error = why; } }
            Ok((writes, said)) => {
                self.write("Fades", cx, |e| e.set_fades(&writes));
                LAST.with(|l| *l.borrow_mut() = Some(v));
                self.fades = None;
                self.status(format!("{said}. Cmd+Z takes it back."));
            }
        }
        cx.notify();
    }

    fn fades_change(&mut self, g: Set, s: &str, cx: &mut Context<Self>) {
        let Some(f) = self.fades.as_mut() else { return };
        g(&mut f.v, s);
        f.error.clear();
        cx.notify();
    }
    /// A preset's click: its settings in the dialog, the ms fields and the name too (Apply still writes them).
    fn fades_pick(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(f) = self.fades.as_mut() else { return };
        let Some(p) = f.presets.iter().find(|p| p.name == name).cloned() else { return };
        f.v = p.v;
        for w in [Which::In, Which::Out, Which::Xf] {
            let s = ms_text(*f.ms_of(w));
            f.field(w).update(cx, |e, cx| e.set_text(s, cx));
        }
        f.name.update(cx, |e, cx| e.set_text(p.name, cx));
        cx.notify();
    }
    /// Save Preset (`save`) or Delete Preset under the typed name.
    fn fades_preset(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(f) = self.fades.as_mut() else { return };
        let name = f.name.read(cx).text().trim().to_string();
        if name.is_empty() { return self.status("Type a name for the preset first"); }
        f.presets = if save { fd::with_preset(&f.presets, &name, &f.v) } else { f.presets.iter().filter(|p| p.name != name).cloned().collect() };
        fd::save_presets(&f.presets);
        self.status(if save { format!("Fade preset “{name}” saved") } else { format!("Fade preset “{name}” deleted") });
        cx.notify();
    }

    /// The dialog (timeline_float.rs).
    pub(super) fn fades_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.fades.as_ref()?;
        let v = f.v.clone();
        let (edits, range) = (f.edits, f.range);
        let fields = (f.fin.clone(), f.fout.clone(), f.xf.clone());
        let presets = f.presets.clone();
        let name_field = f.name.clone();
        let error = f.error.clone();
        let plural = |n: usize, w: &str| if n == 1 { format!("1 {w}") } else { format!("{n} {w}s") };
        let what = [plural(f.clips, "clip"), if edits > 0 { format!("{} where clips meet", plural(edits, "edit")) } else { String::new() }]
            .into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ");
        let what = if range { format!("The selection: {what}.") } else { format!("{what}.") };
        let me = cx.entity().downgrade();
        // A control's change: writes the settings through `g`.
        let set = |g: Set| { let me = me.clone(); move |s: &str, cx: &mut gpui::App| { me.update(cx, |t, cx| t.fades_change(g, s, cx)).ok(); } };
        let ms_box = |field: Entity<TextField>, on: bool| div().flex().items_center().gap(theme::sp(1.5)).when(!on, |d| d.opacity(theme::O_DISABLED))
            .child(div().w(px(MS_W)).flex_none().child(field)).child(small("ms", theme::FG_2));
        let shapes = |id: &'static str, s: &Shape, on: bool, g: Set| {
            let mut sel = Select::new(id, fd::shape_id(s)).width(SHAPE_W).disabled(!on);
            for (k, l, _) in fd::SHAPES.iter() { sel = sel.option(*k, *l); }
            if fd::shape_id(s) == "curve" { sel = sel.option("curve", "Curved (as drawn)"); }
            let u = set(g);
            sel.on_change(move |k, _, cx| u(k, cx))
        };
        let check = |id: &'static str, label: &'static str, on: bool, g: Set| {
            let u = set(g);
            Checkbox::new(id, label, on).on_toggle(move |on, _, cx| u(if on { "1" } else { "" }, cx))
        };
        let row = || div().flex().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM));
        let lead = |e: AnyElement| div().w(px(LABEL_W)).flex_none().child(e);
        let can_xf = v.xf.on && edits > 0;
        let mut body = div().flex().flex_col().gap(theme::sp(2.5))
            .child(small(what, theme::FG_2))
            .child(row().child(lead(check("fades-in", "Fade In", v.fin.on, |v, s| v.fin.on = !s.is_empty()).into_any_element()))
                .child(ms_box(fields.0, v.fin.on)).child(curve(v.fin.shape.clone(), true, v.fin.on))
                .child(shapes("fades-in-shape", &v.fin.shape, v.fin.on, |v, k| v.fin.shape = fd::shape_of(k, &v.fin.shape))))
            .child(row().child(lead(check("fades-out", "Fade Out", v.fout.on, |v, s| v.fout.on = !s.is_empty()).into_any_element()))
                .child(ms_box(fields.1, v.fout.on)).child(curve(v.fout.shape.clone(), false, v.fout.on))
                .child(shapes("fades-out-shape", &v.fout.shape, v.fout.on, |v, k| v.fout.shape = fd::shape_of(k, &v.fout.shape))));
        // Crossfades: off when no clips meet; across a range they reach its ends.
        let xf_check: AnyElement = if edits > 0 { check("fades-xf", "Crossfades", v.xf.on, |v, s| v.xf.on = !s.is_empty()).into_any_element() }
            else { div().opacity(theme::O_DISABLED).child(Checkbox::new("fades-xf", "Crossfades", false)).into_any_element() };
        let mut link = Select::new("fades-xf-link", v.xf.link.clone()).width(SHAPE_W).disabled(!can_xf);
        for (k, l) in fd::LINKS { link = link.option(k, l); }
        let u = set(|v, k| v.xf.link = k.into());
        let link = link.on_change(move |k, _, cx| u(k, cx));
        body = body.child(row().child(lead(xf_check))
            .child(if range { small("Across the selection", theme::FG_2).into_any_element() } else { ms_box(fields.2, can_xf).into_any_element() })
            .child(div().flex_1()).child(link));
        if !range {
            let mut place = Select::new("fades-xf-place", v.xf.place.clone()).width(260.).disabled(!can_xf);
            for (k, l) in fd::PLACES { place = place.option(k, l); }
            let u = set(|v, k| v.xf.place = k.into());
            let place = place.on_change(move |k, _, cx| u(k, cx));
            body = body.child(row().child(div().w(px(LABEL_W)).flex_none().child(small("Crossfade place", theme::FG_2))).child(place));
        }
        body = body.child(small(fd::note(edits), theme::FG_2));
        // Presets: one button per preset, then the name with Save Preset and Delete Preset.
        let mut list = div().flex().flex_wrap().items_center().gap(theme::sp(1.5)).pt(theme::sp(2.5)).border_t_1().border_color(crate::kit::line::edge_color())
            .child(div().w(px(LABEL_W)).flex_none().child(small("Presets", theme::FG_2)));
        if presets.is_empty() { list = list.child(small("None saved yet", theme::FG_2)); }
        for (i, p) in presets.iter().enumerate() {
            let (w, n) = (me.clone(), p.name.clone());
            list = list.child(Push::new(("fades-preset", i), p.name.clone()).small()
                .info(format!("{}: puts its fades and crossfade in the dialog (Apply writes them)", p.name))
                .on_click(move |_, _, cx| { w.update(cx, |t, cx| t.fades_pick(&n, cx)).ok(); }));
        }
        let (m1, m2) = (me.clone(), me.clone());
        body = body.child(list).child(div().flex().items_center().gap(theme::sp(2.))
            .child(div().w(px(LABEL_W)).flex_none())
            .child(div().flex_1().min_w_0().child(name_field))
            .child(Push::new("fades-preset-save", "Save Preset").small().info("Save Preset: keeps these settings under the typed name, on this computer")
                .on_click(move |_, _, cx| { m1.update(cx, |t, cx| t.fades_preset(true, cx)).ok(); }))
            .child(Push::new("fades-preset-delete", "Delete Preset").small().info("Delete Preset: removes the preset with the typed name")
                .on_click(move |_, _, cx| { m2.update(cx, |t, cx| t.fades_preset(false, cx)).ok(); })));
        if !error.is_empty() { body = body.child(small(error, theme::DANGER)); }
        let (a, b) = (me.clone(), me);
        body = body.child(div().flex().justify_end().gap(theme::sp(2.))
            .child(Push::new("fades-cancel", "Cancel").on_click(move |_, _, cx| { a.update(cx, |t, cx| t.fades_close(cx)).ok(); }))
            .child(Push::new("fades-ok", "Apply").tone(Tone::Main).on_click(move |_, _, cx| { b.update(cx, |t, cx| t.fades_apply(cx)).ok(); })));
        Some(self.float_panel("fades-panel", "Fades", PANEL_W, room, |t, cx| t.fades_close(cx), body, cx))
    }
}

/// The fade's curve as the engine plays it (FadesSheet.tsx Curve): 40 x 20 px on the page color, in the accent.
fn curve(shape: Shape, rising: bool, on: bool) -> impl IntoElement {
    div().w(theme::sp(10.)).h(theme::sp(5.)).flex_none().rounded(px(theme::R1)).bg(theme::c(theme::PAGE)).when(!on, |d| d.opacity(theme::O_DISABLED))
        .child(canvas(|_, _, _| (), move |b: Bounds<Pixels>, _, window: &mut Window, _| {
            let (x0, y0) = (f32::from(b.origin.x), f32::from(b.origin.y));
            let mut pb = PathBuilder::stroke(px(theme::LINE_W));
            for i in 0..=24 {
                let u = i as f64 / 24.0;
                let g = shape.gain(if rising { u } else { 1.0 - u }) as f32;
                let p = point(px(x0 + u as f32 * 40.0), px(y0 + 18.0 - g * 16.0));
                if i == 0 { pb.move_to(p) } else { pb.line_to(p) }
            }
            if let Ok(p) = pb.build() { window.paint_path(p, theme::c(theme::ACCENT)); }
        }).size_full())
}

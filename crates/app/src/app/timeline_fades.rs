//! Fades… (Edit menu, Cmd+F; Pro Tools' Fades dialog; web ui/FadesSheet.tsx): a fade in and a fade out for the picked
//! audio clips, each on or off with a length in ms and a shape (Linear, Equal Power). An off fade is taken away. The
//! logic is editor_core::fade_dialog; crossfades keep their own command (F). One Undo step. The person's presets (web
//! fadePresets.ts; the old window's come over) load with a click; Save Preset keeps the settings under the typed name.
use super::timeline_float::small;
use super::Timeline;
use crate::fade_dialog::{self, Settings};
use crate::kit::{theme, Checkbox, FieldEvent, Push, Seg, TextField, Tone};
use gpui::{AnyElement, Context, Entity, Subscription, div, prelude::*, px};

const PANEL_W: f32 = 380.0;
const PANEL_H: f32 = 268.0;
const LABEL_W: f32 = 92.0;
const MS_W: f32 = 64.0;
const NAME_W: f32 = 150.0; // the preset name's field

/// The open dialog.
pub struct Fades {
    v: Settings,
    fin: Entity<TextField>,
    fout: Entity<TextField>,
    /// The preset name typed for Save Preset and Delete Preset.
    name: Entity<TextField>,
    presets: Vec<fade_dialog::Preset>,
    _subs: Vec<Subscription>,
}

fn ms_text(ms: f64) -> String { format!("{:.0}", ms) }

impl Timeline {
    /// Edit › Fades…: opens the dialog for the picked audio clips (again: closes it).
    pub(super) fn fades_dialog(&mut self, cx: &mut Context<Self>) {
        if self.fades.is_some() { return self.fades_close(cx); }
        let Some(doc) = self.doc.clone() else { return };
        let song = doc.read(cx).song.clone();
        let ids = self.picked_clips(cx);
        let clips: Vec<_> = song.clips.iter().filter(|c| ids.contains(&c.id) && c.blob.is_some() && c.notes.is_none()).map(|c| &**c).collect();
        if clips.is_empty() { return self.status("Fades: select audio clips, or a range of time on them, first"); }
        if self.strip.is_some() { self.strip_close(cx); }
        if self.quant.is_some() { self.quant_close(cx); }
        if self.process.is_some() { self.process_close(cx); }
        let v = fade_dialog::start(&song, &clips);
        let mk = |ms: f64, cx: &mut Context<Self>| cx.new(|cx| { let mut t = TextField::new("", cx); t.set_text(ms_text(ms), cx); t });
        let (fin, fout) = (mk(v.fin.ms, cx), mk(v.fout.ms, cx));
        let subs = [(fin.clone(), true), (fout.clone(), false)].into_iter().map(|(e, is_in)| cx.subscribe(&e, move |t: &mut Self, e, ev: &FieldEvent, cx| {
            let Some(f) = t.fades.as_mut() else { return };
            let one = if is_in { &mut f.v.fin } else { &mut f.v.fout };
            match ev {
                FieldEvent::Changed(x) => if let Ok(x) = x.trim().parse::<f64>() { one.ms = x.clamp(0.0, 10_000.0); },
                FieldEvent::Submit(_) | FieldEvent::Cancel => { let s = ms_text(one.ms); e.update(cx, |e, cx| e.set_text(s, cx)); }
            }
            cx.notify();
        })).collect();
        let name = cx.new(|cx| TextField::new("Preset name", cx));
        self.fades = Some(Fades { v, fin, fout, name, presets: fade_dialog::presets(), _subs: subs });
        cx.notify();
    }
    pub(super) fn fades_close(&mut self, cx: &mut Context<Self>) { self.fades = None; cx.notify(); }

    /// A preset's click: its settings into the dialog (Apply still writes them).
    fn fades_load(&mut self, i: usize, cx: &mut Context<Self>) {
        let Some(f) = self.fades.as_mut() else { return };
        let Some(p) = f.presets.get(i).cloned() else { return };
        f.v = p.settings();
        let (a, b, n) = (ms_text(f.v.fin.ms), ms_text(f.v.fout.ms), p.name.clone());
        let (fin, fout, name) = (f.fin.clone(), f.fout.clone(), f.name.clone());
        fin.update(cx, |e, cx| e.set_text(a, cx));
        fout.update(cx, |e, cx| e.set_text(b, cx));
        name.update(cx, |e, cx| e.set_text(n, cx));
        cx.notify();
    }
    /// Save Preset (`save`) or Delete Preset under the typed name.
    fn fades_preset(&mut self, save: bool, cx: &mut Context<Self>) {
        let Some(f) = self.fades.as_mut() else { return };
        let name = f.name.read(cx).text().trim().to_string();
        if name.is_empty() { return self.status("Type a name for the preset first"); }
        if save { fade_dialog::save_preset(&name, &f.v); } else { fade_dialog::delete_preset(&name); }
        f.presets = fade_dialog::presets();
        self.status(if save { format!("Fade preset “{name}” saved") } else { format!("Fade preset “{name}” deleted") });
        cx.notify();
    }

    fn fades_apply(&mut self, cx: &mut Context<Self>) {
        let Some(doc) = self.doc.clone() else { return };
        let Some(f) = self.fades.as_ref() else { return };
        let v = f.v.clone();
        let song = doc.read(cx).song.clone();
        let ids = self.picked_clips(cx);
        let clips: Vec<_> = song.clips.iter().filter(|c| ids.contains(&c.id) && c.blob.is_some() && c.notes.is_none()).map(|c| &**c).collect();
        let xf: std::collections::HashMap<&str, Option<f64>> = clips.iter().map(|c| (c.id.as_str(), c.xf)).collect();
        let edits: Vec<_> = fade_dialog::apply(&song, &clips, &v).into_iter().map(|(id, val)| { let x = xf.get(id.as_str()).copied().flatten(); (id, val, x, None) }).collect();
        if edits.is_empty() { return self.fades_close(cx); }
        let n = edits.len();
        self.write("Fades", cx, |e| e.set_fades(&edits));
        self.fades = None;
        self.status(format!("Fades set on {n} clip{}", if n == 1 { "" } else { "s" }));
        cx.notify();
    }

    /// The dialog (timeline_float.rs).
    pub(super) fn fades_panel(&mut self, room: (f32, f32), cx: &mut Context<Self>) -> Option<AnyElement> {
        let f = self.fades.as_ref()?;
        let v = f.v.clone();
        let (fin, fout, name_field) = (f.fin.clone(), f.fout.clone(), f.name.clone());
        let names: Vec<String> = f.presets.iter().map(|p| p.name.clone()).collect();
        let n = self.picked_clips(cx).len();
        let me = |c: &mut Context<Self>| c.entity().downgrade();
        let row = |id: &'static str, label: &'static str, on: bool, field: Entity<TextField>, eqp: bool, is_in: bool, cx: &mut Context<Self>| {
            let (m1, m2) = (me(cx), me(cx));
            let check = Checkbox::new(id, label, on).on_toggle(move |on, _, cx| { m1.update(cx, |t, cx| if let Some(f) = t.fades.as_mut() {
                (if is_in { &mut f.v.fin } else { &mut f.v.fout }).on = on; cx.notify(); }).ok(); });
            let shape = Seg::new(if is_in { "fades-in-shape" } else { "fades-out-shape" }, if eqp { "eqp" } else { "lin" }).small().item("lin", "Linear").item("eqp", "Equal Power")
                .on_change(move |id, _, cx| { let e = id.as_ref() == "eqp"; m2.update(cx, |t, cx| if let Some(f) = t.fades.as_mut() {
                    (if is_in { &mut f.v.fin } else { &mut f.v.fout }).eqp = e; cx.notify(); }).ok(); });
            div().flex().items_center().gap(theme::sp(2.)).min_h(px(theme::H_CTL_SM)).when(!on, |d| d.opacity(0.9))
                .child(div().w(px(LABEL_W)).flex_none().child(check))
                .child(div().flex().items_center().gap(theme::sp(1.5)).when(!on, |d| d.opacity(0.4)).child(div().w(px(MS_W)).flex_none().child(field)).child("ms"))
                .child(shape)
        };
        let (a, b, c, d) = (me(cx), me(cx), me(cx), me(cx));
        let mut list = div().flex().flex_wrap().items_center().gap(theme::sp(1.5)).child(div().w(px(LABEL_W)).flex_none().child("Presets"));
        if names.is_empty() { list = list.child(small("None saved yet", theme::FG_2)); }
        for (i, nm) in names.into_iter().enumerate() {
            let w = me(cx);
            list = list.child(Push::new(gpui::SharedString::from(format!("fades-preset-{i}")), nm).small().on_click(move |_, _, cx| { w.update(cx, |t, cx| t.fades_load(i, cx)).ok(); }));
        }
        let save_row = div().flex().flex_wrap().items_center().gap(theme::sp(2.))
            .child(div().w(px(NAME_W)).flex_none().child(name_field))
            .child(Push::new("fades-preset-save", "Save Preset").small().on_click(move |_, _, cx| { c.update(cx, |t, cx| t.fades_preset(true, cx)).ok(); }))
            .child(Push::new("fades-preset-delete", "Delete Preset").small().on_click(move |_, _, cx| { d.update(cx, |t, cx| t.fades_preset(false, cx)).ok(); }));
        let body = div().flex().flex_col().gap(theme::sp(2.))
            .child(small(format!("{n} clip{}. The first clip's fades start the dialog.", if n == 1 { "" } else { "s" }), theme::FG_2))
            .child(row("fades-in", "Fade In", v.fin.on, fin, v.fin.eqp, true, cx))
            .child(row("fades-out", "Fade Out", v.fout.on, fout, v.fout.eqp, false, cx))
            .child(small("An off fade is taken away. Crossfades keep their places and shapes: F makes them.", theme::FG_2))
            .child(list)
            .child(save_row)
            .child(div().flex().justify_end().gap(theme::sp(2.))
                .child(Push::new("fades-cancel", "Cancel").on_click(move |_, _, cx| { a.update(cx, |t, cx| t.fades_close(cx)).ok(); }))
                .child(Push::new("fades-ok", "Apply").tone(Tone::Main).on_click(move |_, _, cx| { b.update(cx, |t, cx| t.fades_apply(cx)).ok(); })));
        Some(self.float_panel("fades-panel", "Fades", (PANEL_W, PANEL_H), room, |t, cx| t.fades_close(cx), body, cx))
    }
}

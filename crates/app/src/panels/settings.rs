//! Set Start Timecode (File menu, or a click on the picture header's Starts line): the project's Start Timecode and its
//! frame rate, as Pro Tools' Session Start, shared by everyone. With a picture the picture sets it (read only here; Spot
//! Video moves it). It was the Project Settings window until Leo removed that (2026-12-02): tempo lives in the toolbar,
//! the picture's frame rate on its header's rate line.
use super::state::Doc;
use super::timecode::{frames_to_tc, rate_id, rate_label, tc_to_frames, Rate, RATES};
use crate::kit::{sheet, theme, FieldEvent, Push, Select, TextField, Tone};
use gpui::{Context, Entity, EventEmitter, SharedString, Subscription, Window, div, prelude::*, px};
use serde_json::Value;

#[derive(Clone, Debug, PartialEq)]
pub enum SettingsEvent { Close }

/// The song's start: (frames, rate, from the picture).
pub fn start_of(song: &project::Song) -> (f64, Rate, bool) {
    let from_picture = song.picture.video.as_ref().is_some_and(|v| !v.is_null());
    let v = song.picture.start_tc.as_ref().or_else(|| song.meta_extra.get("startTc"));
    match v.and_then(Value::as_array) {
        Some(a) if a.len() >= 2 => (
            a[0].as_f64().unwrap_or(0.0),
            Rate { fps: a[1].as_f64().unwrap_or(25.0), df: a.get(2).and_then(Value::as_bool).unwrap_or(false) },
            from_picture,
        ),
        _ => (0.0, Rate { fps: 25.0, df: false }, from_picture),
    }
}

pub struct SettingsSheet {
    doc: Entity<Doc>,
    text: Entity<TextField>,
    rate: Rate,
    error: Option<String>,
    read_only: bool,
    _subs: Vec<Subscription>,
}

impl EventEmitter<SettingsEvent> for SettingsSheet {}

impl SettingsSheet {
    pub fn new(doc: Entity<Doc>, can_edit: bool, cx: &mut Context<Self>) -> Self {
        let (frames, rate, from_picture) = start_of(&doc.read(cx).song);
        let text = cx.new(|cx| {
            let mut f = TextField::new("01:00:00:00", cx);
            f.set_text(frames_to_tc(frames, rate), cx);
            f
        });
        let subs = vec![cx.subscribe(&text, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
            FieldEvent::Submit(_) => this.save(cx),
            FieldEvent::Cancel => cx.emit(SettingsEvent::Close),
            FieldEvent::Changed(_) => { this.error = None; cx.notify(); }
        })];
        SettingsSheet { doc, text, rate, error: None, read_only: !can_edit || from_picture, _subs: subs }
    }
    fn save(&mut self, cx: &mut Context<Self>) {
        if self.read_only { return cx.emit(SettingsEvent::Close); }
        let Some(f) = tc_to_frames(self.text.read(cx).text(), self.rate) else {
            self.error = Some("Type the start as a timecode, such as 01:00:00:00.".into());
            return cx.notify();
        };
        let r = self.rate;
        self.doc.update(cx, |d, cx| d.write("Set Start Timecode", cx, |e| e.set_start_tc(f, r.fps, r.df)));
        cx.emit(SettingsEvent::Close);
    }
}

impl Render for SettingsSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let from_picture = start_of(&self.doc.read(cx).song).2;
        let view = cx.entity().downgrade();
        let mut sel = Select::new("start-rate", rate_id(self.rate)).width(180.).disabled(self.read_only);
        for (id, label, _) in RATES { sel = sel.option(id, label); }
        let sel = sel.on_change(move |v: &SharedString, _, cx| {
            if let Some((_, _, r)) = RATES.iter().find(|(id, _, _)| *id == v.as_ref()) {
                let r = *r;
                view.update(cx, |this, cx| { this.rate = r; cx.notify(); }).ok();
            }
        });
        let lw = 110.0;
        sheet::sheet("Start Timecode", theme::P_PANEL_LG,
            div().flex().flex_col().gap(theme::sp(2.5))
                // Read only (the picture sets it, or a view-only project): words, not a field that takes typing Done drops.
                .child(if self.read_only {
                    sheet::field_row("Start Timecode", lw, div().text_size(px(theme::T_BASE)).child(self.text.read(cx).text().to_string()), None)
                } else {
                    sheet::field_row_to("Start Timecode", lw, &self.text, div().w(theme::sp(45.)).child(self.text.clone()), None, cx)
                })
                .child(sheet::field_row("Frame Rate", lw,
                    if from_picture { div().text_size(px(theme::T_BASE)).child(rate_label(self.rate)).into_any_element() } else { sel.into_any_element() }, None))
                .when(from_picture, |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("The picture sets it. Spot Video in the picture track's menu moves it.")))
                .when_some(self.error.clone(), |d, e| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(e)))
                .child(div().flex().justify_end().gap(theme::sp(2.))
                    .when(!self.read_only, |d| d.child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(SettingsEvent::Close)))))
                    .child(Push::new("ok", if self.read_only { "Done" } else { "Save" }).tone(Tone::Main).on_click(cx.listener(|this, _, _, cx| this.save(cx))))),
        )
    }
}

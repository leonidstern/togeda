//! Tracks from another project (web arrange/ui/TrackCopy.tsx): the picker of Import Tracks… (the tracks of a project
//! picked in the Finder, with a tick each, and where their time goes) and Save as New Project…'s sheet (a name, and
//! the selected time when there is one). Both only collect the choice and say it in an event; the shell does the
//! work (shell/trackcopy.rs: the files, the engine, one Undo step) with `editor_core::trackcopy`.
use crate::kit::ScrollBar;
use crate::kit::{sheet, theme, Checkbox, FieldEvent, Push, Seg, TextField, Tone};
use editor_core::trackcopy::{Place, Row, SavePlan, Source};
use gpui::{App, Context, Entity, EventEmitter, FocusHandle, SharedString, Subscription, Window, div, prelude::*, px};
use std::rc::Rc;

#[derive(Clone)]
pub enum PickEvent { Cancel, Go { ids: Vec<String>, place: Place } }

/// Import Tracks from “name”: its audio tracks, none ticked.
pub struct TrackPickSheet {
    src: Rc<Source>,
    rows: Vec<Row>,
    on: Vec<String>,
    place: Place,
    busy: bool,
    error: String,
    focus: FocusHandle,
}
impl EventEmitter<PickEvent> for TrackPickSheet {}

impl TrackPickSheet {
    pub fn new(src: Rc<Source>, cx: &mut Context<Self>) -> Self {
        let rows = src.rows();
        // Bring Back Tracks: the tracks deleted since the version start ticked.
        let on = src.gone_since();
        TrackPickSheet { src, rows, on, place: Place::Time, busy: false, error: String::new(), focus: cx.focus_handle() }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// The import is running (the button says so) or failed (the sheet says why and stays).
    pub fn set_state(&mut self, busy: bool, error: &str, cx: &mut Context<Self>) {
        self.busy = busy;
        self.error = error.to_string();
        cx.notify();
    }
    fn go(&mut self, cx: &mut Context<Self>) {
        if self.on.is_empty() || self.busy { return; }
        // In the source's order, whatever order they were ticked in.
        let ids = self.rows.iter().filter(|r| self.on.contains(&r.id)).map(|r| r.id.clone()).collect();
        cx.emit(PickEvent::Go { ids, place: self.place });
    }
}

impl Render for TrackPickSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.on.len();
        let back = self.src.back.is_some();
        let title = if back { format!("Bring Back Tracks from “{}”", self.src.name) } else { format!("Import Tracks from “{}”", self.src.name) };
        let mut list = div().id("pick-rows").flex().flex_col().gap(theme::sp(1.)).max_h(theme::sp(75.)).overflow_y_scroll();
        for (i, r) in self.rows.iter().enumerate() {
            let (id, view) = (r.id.clone(), cx.entity().downgrade());
            list = list.child(div().flex().items_center().gap(theme::sp(2.))
                .child(div().flex_1().min_w_0().child(Checkbox::new(("pick", i), r.name.clone(), self.on.contains(&r.id)).on_toggle(move |on, _, cx| {
                    let id = id.clone();
                    view.update(cx, |t, cx| { if on { if !t.on.contains(&id) { t.on.push(id) } } else { t.on.retain(|x| x != &id) } cx.notify(); }).ok();
                })))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_3)).child(r.info.clone())));
        }
        if self.rows.is_empty() { list = list.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child("It has no audio tracks.")); }
        let view = cx.entity().downgrade();
        let place = Seg::new("place", if self.place == Place::Time { "time" } else { "insert" }).fill()
            .item("time", "At Their Time").item("insert", "At the Insert Line")
            .on_change(move |v: &SharedString, _, cx: &mut App| {
                let at = if v.as_ref() == "insert" { Place::Insert } else { Place::Time };
                view.update(cx, |t, cx| { t.place = at; cx.notify(); }).ok();
            });
        let word = if n == 1 { "Track" } else { "Tracks" };
        let verb = if back { "Bring Back" } else { "Import" };
        let label = if self.busy { "Working…".to_string() } else if n == 0 { format!("{verb} Tracks") } else { format!("{verb} {n} {word}") };
        div().size_full().track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &gpui::KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(PickEvent::Cancel) }))
            .child(sheet::sheet(title, theme::P_SHEET,
                div().flex().flex_col().gap(theme::sp(2.5))
                    .child(list.scroll_bar("pick-rows"))
                    .when(!back, |d| d.child(sheet::field_row("Place", 40.0, place, None)))
                    .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(if back {
                        "They come back at their own time as new tracks. A track that is still here comes back beside it with the version's name."
                    } else { "Sends go to returns with the same name here (up to 4). The audio is copied into this project's folder." }))
                    .when(!self.error.is_empty(), |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(self.error.clone())))
                    .child(div().flex().items_center().gap(theme::sp(2.))
                        .child(div().flex_1())
                        .child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(PickEvent::Cancel))))
                        .child(Push::new("go", label).tone(Tone::Main).disabled(n == 0 || self.busy).on_click(cx.listener(|this, _, _, cx| this.go(cx)))))))
    }
}

#[derive(Clone)]
pub enum SaveEvent { Cancel, Create { name: String, ids: Vec<String>, only_range: bool } }

/// Save as New Project…: a name, and Only bars 3 to 5 (the selection) when time is selected.
pub struct SaveSheet {
    name: Entity<TextField>,
    typed: String,
    plan: SavePlan,
    /// "bars 3 to 5" of the selected time, when there is one.
    range_text: Option<String>,
    only_range: bool,
    busy: bool,
    error: String,
    _sub: Subscription,
}
impl EventEmitter<SaveEvent> for SaveSheet {}

impl SaveSheet {
    pub fn new(default_name: String, plan: SavePlan, range_text: Option<String>, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| { let mut f = TextField::new("Name", cx); f.set_text(default_name.clone(), cx); f });
        let sub = cx.subscribe(&name, |this: &mut Self, _, ev: &FieldEvent, cx| {
            match ev {
                FieldEvent::Changed(s) => this.typed = s.clone(),
                FieldEvent::Submit(_) => this.create(cx),
                FieldEvent::Cancel => cx.emit(SaveEvent::Cancel),
            }
            cx.notify();
        });
        let only_range = range_text.is_some();
        SaveSheet { name, typed: default_name, plan, range_text, only_range, busy: false, error: String::new(), _sub: sub }
    }
    pub fn name_field(&self) -> Entity<TextField> { self.name.clone() }
    pub fn set_state(&mut self, busy: bool, error: &str, cx: &mut Context<Self>) {
        self.busy = busy;
        self.error = error.to_string();
        cx.notify();
    }
    fn create(&mut self, cx: &mut Context<Self>) {
        if self.typed.trim().is_empty() || self.busy { return; }
        cx.emit(SaveEvent::Create { name: self.typed.trim().to_string(), ids: self.plan.tracks.clone(), only_range: self.only_range && self.range_text.is_some() });
    }
}

impl Render for SaveSheet {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let n = self.plan.tracks.len();
        let view = cx.entity().downgrade();
        sheet::sheet(format!("New Project from {n} {}", if n == 1 { "Track" } else { "Tracks" }), theme::P_SHEET,
            div().flex().flex_col().gap(theme::sp(2.5))
                .child(sheet::field_row_to("Name", 48.0, &self.name, div().flex_1().child(self.name.clone()), None, cx))
                .when_some(self.range_text.clone(), |d, t| d.child(Checkbox::new("only-range", format!("Only {t} (the selection)"), self.only_range).on_toggle(move |on, _, cx| {
                    view.update(cx, |s, cx| { s.only_range = on; cx.notify(); }).ok();
                })))
                .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(format!("{} It becomes a project of its own, with its own copy of the audio.", self.plan.summary)))
                .when(!self.error.is_empty(), |d| d.child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::DANGER)).child(self.error.clone())))
                .child(div().flex().items_center().gap(theme::sp(2.))
                    .child(div().flex_1())
                    .child(Push::new("cancel", "Cancel").on_click(cx.listener(|_, _, _, cx| cx.emit(SaveEvent::Cancel))))
                    .child(Push::new("create", if self.busy { "Creating…" } else { "Create Project" }).tone(Tone::Main)
                        .disabled(self.typed.trim().is_empty() || self.busy).on_click(cx.listener(|this, _, _, cx| this.create(cx))))))
    }
}

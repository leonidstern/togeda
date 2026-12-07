//! The Detail View's bar (web ui/Bottom.tsx): Clip | Track, the open clip's color square, editable name and
//! "on <track>" (Track View: the track's name and plug-in count), and on the right Mute, Reverse, Zoom to Clip and Hide
//! with their keys. The bar owns the person's Clip/Track switch, whether the Detail View is hidden (both kept per
//! person) and how tall it is (this person's, per project: its top edge drags); the shell mounts what it chooses under it. Reverse is for audio clips (greyed on a MIDI clip).
use super::state::Doc;
use crate::kit::{line, theme, FieldEvent, Push, Seg, TextField, Tone};
use editor_core::detail::{follow, Picks, View};
use gpui::{Context, Entity, EventEmitter, Focusable, SharedString, Subscription, Window, div, prelude::*, px};
use project::edit::ClipFields;

/// What the bar asks of the shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BarEvent { Zoom, Hide, Reverse }

pub struct DetailBar {
    doc: Entity<Doc>,
    name: Entity<TextField>,
    view: View,
    hidden: bool,
    picks: Picks,
    /// The height for the project open now (prefs key `detailH:<project>`, read once per project), else the last one
    /// set in any project, else 304.
    height: editor_core::detail::HeightCache,
    /// What the name field last showed (clip id, name), so a rename elsewhere refreshes it.
    shown: Option<(String, String)>,
    /// The roll or the Clip View draws the bar's ends in its own row (pick 1).
    merged: bool,
    /// Track View, whose view and columns switch from this bar (Bitwig's way, Leo 2026-12-05).
    devices: Option<gpui::WeakEntity<super::devices::DevicePanel>>,
    _subs: Vec<Subscription>,
}
impl EventEmitter<BarEvent> for DetailBar {}

impl DetailBar {
    pub fn new(doc: Entity<Doc>, cx: &mut Context<Self>) -> Self {
        let name = cx.new(|cx| TextField::new("", cx).light().sm());
        let subs = vec![
            cx.observe(&doc, |_, _, cx| cx.notify()),
            cx.subscribe(&name, |this: &mut Self, _, ev: &FieldEvent, cx| match ev {
                FieldEvent::Submit(s) => { this.rename(s.trim(), cx); this.shown = None; cx.notify(); }
                FieldEvent::Cancel => { this.shown = None; cx.notify(); }
                FieldEvent::Changed(_) => {}
            }),
        ];
        let view = crate::prefs::get("detail").and_then(|v| v.as_str().map(View::from_code)).unwrap_or(View::Track);
        let hidden = crate::prefs::get_bool("detailHidden") == Some(true);
        DetailBar { doc, name, view, hidden, picks: Picks::default(), height: Default::default(), shown: None, merged: false, devices: None, _subs: subs }
    }
    pub fn view(&self) -> View { self.view }
    /// Track View's switches live in this bar: its view and its two columns.
    pub fn set_devices(&mut self, d: &Entity<super::devices::DevicePanel>, cx: &mut Context<Self>) {
        self._subs.push(cx.observe(d, |_, _, cx| cx.notify()));
        self.devices = Some(d.downgrade());
    }
    pub fn hidden(&self) -> bool { self.hidden }
    pub fn toggle_hidden(&mut self, cx: &mut Context<Self>) {
        self.hidden = !self.hidden;
        crate::prefs::set("detailHidden", self.hidden.into());
        cx.notify();
    }
    /// Shows Track View (a header's "+" or an insert's menu), the detail area too when it was hidden.
    pub fn show_track(&mut self, cx: &mut Context<Self>) {
        if self.hidden { self.toggle_hidden(cx); }
        self.set_view(View::Track, cx);
    }
    /// Clip View or Track View (Live's Shift+Tab, Logic's Option+Shift+D): the other one, the area shown if hidden.
    pub fn toggle_view(&mut self, cx: &mut Context<Self>) {
        if self.hidden { self.toggle_hidden(cx); }
        self.set_view(if self.view == View::Clip { View::Track } else { View::Clip }, cx);
    }
    fn set_view(&mut self, v: View, cx: &mut Context<Self>) {
        if self.view == v { return; }
        self.view = v;
        crate::prefs::set("detail", v.code().into());
        cx.notify();
    }
    fn height_key(&self, cx: &gpui::App) -> String {
        let e = &self.doc.read(cx).edit;
        crate::prefs::project_key("detailH", e.project_id(), &e.path)
    }
    /// How tall this person wants the Detail View in this project (the shell fits it to the window).
    pub fn height(&mut self, cx: &gpui::App) -> f32 {
        let key = self.height_key(cx);
        if let Some(h) = self.height.get(&key) { return h; }
        let h = crate::prefs::get_f64(&key).or_else(|| crate::prefs::get_f64("detailH")).map_or(editor_core::detail::HEIGHT, |v| v as f32);
        self.height.fill(&key, h);
        h
    }
    /// A drag on the top edge; `keep` (on letting go) saves it for this project and as the next new project's.
    pub fn set_height(&mut self, h: f32, keep: bool, cx: &mut Context<Self>) {
        let key = self.height_key(cx);
        if keep {
            crate::prefs::set(&key, h.into());
            crate::prefs::set("detailH", h.into());
            self.height.keep(&key, h);
        } else {
            self.height.show(&key, h);
        }
        cx.notify();
    }
    /// Drops a height shown but not kept: back to the one from before the drag (another project's kept height since
    /// then doesn't change this one).
    pub fn forget_height(&mut self, cx: &mut Context<Self>) {
        self.height.forget();
        cx.notify();
    }
    /// The shell's pick: the open clip. A new pick shows its side.
    pub fn set_context(&mut self, clip: Option<String>, cx: &mut Context<Self>) {
        // The picture track counts as a track pick (D2), so picking it shows Track View.
        let d = self.doc.read(cx);
        let track = d.selected_track.clone().or_else(|| d.picture_picked.then(|| editor_core::chat::PICTURE.to_string()));
        let now = Picks { clip, track };
        if now != self.picks {
            let v = follow(&self.picks, &now, self.view);
            self.picks = now;
            self.set_view(v, cx);
        }
    }
    fn clip(&self, cx: &gpui::App) -> Option<std::sync::Arc<project::types::Clip>> {
        let id = self.picks.clip.as_ref()?;
        crate::roll::find_clip(&self.doc.read(cx).song, id)
    }
    fn rename(&mut self, s: &str, cx: &mut Context<Self>) {
        let Some(c) = self.clip(cx) else { return };
        if s.is_empty() || s == c.name { return; }
        let (id, n) = (c.id.clone(), s.to_string());
        if crate::roll::is_slot_clip(&self.doc.read(cx).song, &id) {
            self.doc.update(cx, |d, cx| d.write("Rename Clip", cx, move |e| e.set_slot_clip(&id, project::edit::SlotFields { name: Some(n), ..Default::default() })));
            return;
        }
        self.doc.update(cx, |d, cx| d.write("Rename Clip", cx, move |e| e.set_clip(&id, ClipFields { name: Some(n), ..Default::default() })));
    }
    fn mute(&mut self, cx: &mut Context<Self>) {
        let Some(c) = self.clip(cx) else { return };
        let (id, on) = (vec![c.id.clone()], !c.mute);
        self.doc.update(cx, |d, cx| d.write(if on { "Mute Clip" } else { "Unmute Clip" }, cx, move |e| e.set_clip_look(&id, Some(on), None, None)));
    }
}

/// The picture track's words on the bar (B): its file and its cut marks.
fn picture_words(song: &project::types::Song) -> Option<String> {
    let v = song.picture.video.as_ref().filter(|v| v.is_object())?;
    let n = song.picture.cuts.len();
    Some(format!("{} · {n} cut mark{}", v["name"].as_str().unwrap_or("Video"), if n == 1 { "" } else { "s" }))
}

fn dot(c: u32) -> impl IntoElement { div().size(theme::sp(2.)).flex_none().rounded(px(theme::R1)).bg(theme::c(c)) }
fn words(s: impl Into<SharedString>) -> gpui::Div {
    div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.into())
}

/// The bar's two ends (roll pick 1): the Clip | Track switch, the color square and the name at its start; Mute,
/// Reverse, Zoom to Clip and Hide at its end. The piano roll and the Clip View put them in their own one row, so the
/// Detail View has no second bar over a clip; Track View and an empty Clip View draw them as the bar.
pub struct BarEnds { pub left: gpui::Div, pub right: gpui::Div }

impl DetailBar {
    /// While the roll or the Clip View shows (the shell's pick), they draw the ends in their row and the bar draws nothing.
    pub fn set_merged(&mut self, on: bool, cx: &mut Context<Self>) { if self.merged != on { self.merged = on; cx.notify(); } }
    pub fn ends(&mut self, window: &mut Window, cx: &mut Context<Self>) -> BarEnds {
        let song = self.doc.read(cx).song.clone();
        let me = cx.entity().downgrade();
        let clip = self.clip(cx);
        let track_of = |id: &str| song.tracks.iter().find(|t| t.id == id).cloned();
        // Mac glyphs, as the web's keyLabel, so the bar holds on one row.
        let color_of = |i: i64| project::PALETTE[i.rem_euclid(12) as usize];
        let merged = self.merged;
        let seg = {
            let me = me.clone();
            let s = Seg::new("detail-view", self.view.code()).tabs().item("clip", "Clip").item("track", "Track");
            (if merged { s.small() } else { s }).on_change(move |v, _, cx| { let v = View::from_code(v); let _ = me.update(cx, |b, cx| b.set_view(v, cx)); })
        };
        let mut bar = div().flex().flex_none().items_center().gap(theme::sp(if merged { 2. } else { 3. })).child(seg);
        match (self.view, &clip) {
            (View::Clip, Some(c)) => {
                let track = track_of(&c.span.t);
                let col = color_of(c.color.or(track.as_ref().map(|t| t.color)).unwrap_or(0));
                if self.shown.as_ref() != Some(&(c.id.clone(), c.name.clone())) {
                    let first = self.shown.as_ref().is_none_or(|(id, _)| id != &c.id);
                    if first || !self.name.read(cx).focus_handle(cx).is_focused(window) {
                        let n = c.name.clone();
                        self.name.update(cx, |f, cx| f.set_text(n, cx));
                        self.shown = Some((c.id.clone(), c.name.clone()));
                    }
                }
                // As wide as the name (no cut-off words where the bar has room), 160 to 480 px; a longer one scrolls.
                // In the merged row the name field is shorter (up to 140 px) and the track's name goes to the info bar.
                let name_w = editor_core::detail::name_field_w(c.name.chars().count());
                bar = bar.child(dot(col));
                bar = if merged { bar.child(div().w(px(name_w.min(140.))).min_w(theme::sp(30.)).flex_shrink(1.).child(self.name.clone())) }
                    else { bar.child(div().w(px(name_w)).min_w(theme::sp(40.)).flex_shrink(1.).child(self.name.clone()))
                        .child(words(format!("on {}", track.map_or("?".to_string(), |t| t.name)))) };
            }
            (View::Clip, None) => bar = bar.child(words("No clip selected")),
            (View::Track, _) => {
                // Returns and Main have plug-ins too (Main is named "Main" in all text).
                let t = self.doc.read(cx).selected_track.clone().and_then(|id| song.tracks.iter().chain(&song.returns).chain(&song.main).find(|t| t.id == id).cloned());
                if let Some(t) = t {
                    let n = t.fx.len();
                    let main = song.main.iter().any(|m| m.id == t.id);
                    bar = bar.child(dot(color_of(t.color))).child(div().text_size(px(theme::T_BASE)).font_weight(gpui::FontWeight::NORMAL).text_color(theme::c(theme::FG)).child(if main { "Main".to_string() } else { t.name.clone() }))
                        .child(words(format!("{n} plug-in{}", if n == 1 { "" } else { "s" })));
                } else if let Some(p) = self.doc.read(cx).picture_picked.then(|| picture_words(&song)).flatten() {
                    // The picture track (B): its name and what plays.
                    bar = bar.child(div().text_size(px(theme::T_BASE)).text_color(theme::c(theme::FG)).child("Picture")).child(words(p));
                } else { bar = bar.child(words("No track selected")); }
            }
        }
        let track_view = self.view == View::Track && self.devices.is_some() && self.doc.read(cx).selected_track.is_some();
        let ev = |e: BarEvent| { let me = me.clone(); move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut gpui::App| { let _ = me.update(cx, |_, cx| cx.emit(e)); } };
        // The right-hand buttons wrap as one group and stay at the right (a narrow window), never split over two rows.
        let mut right = div().flex().flex_none().items_center().gap(theme::sp(if merged { 2. } else { 3. })).ml_auto();
        // A Session clip has no Mute, Reverse or place on the timeline to zoom to (Live's Clip View for one has none).
        if let (View::Clip, Some(c)) = (self.view, clip.as_ref().filter(|c| !crate::roll::is_slot_clip(&song, &c.id))) {
            let m = me.clone();
            right = right
                .child(Push::new("detail-mute", if c.mute { "Muted" } else { "Mute" }).small().tone(if c.mute { Tone::Lit } else { Tone::Plain })
                    .on_click(move |_, _, cx| { let _ = m.update(cx, |b, cx| b.mute(cx)); }))
                // Mute and Reverse boxed. Zoom to Clip and Hide live in the View menu and their keys (Z, Option+D),
                // not as words on the row (Leo 2026-12-04, "remove this maybe"). Reverse is for audio only.
                .when(c.notes.is_none(), |r| r.child(Push::new("detail-reverse", "Reverse").small().on_click(ev(BarEvent::Reverse))));
        }
        if track_view { right = right.child(self.track_switches(cx)); }
        BarEnds { left: bar, right }
    }
}

impl DetailBar {
    /// Track View's switches (Leo 2026-12-05, "look how bitwig solves it"): Inserts and Strip show or hide the two
    /// columns, then the cards' view. Review is off on a track Claude's newest ask changed nothing on.
    fn track_switches(&self, cx: &mut Context<Self>) -> gpui::Div {
        let Some(dev) = self.devices.as_ref().and_then(|d| d.upgrade()) else { return div() };
        let d = dev.read(cx);
        let (ins, strip) = d.columns();
        let view = d.shown_view(cx);
        let no_review = d.doc.read(cx).agent_settled() && !d.track(cx).is_some_and(|t| d.has_review(&t));
        use editor_core::look::View as V;
        let w = dev.downgrade();
        let mut seg = Seg::new("fx-views", view.code()).small();
        for v in V::ALL { seg = seg.item_off(v.code(), v.label(), v == V::Review && no_review); }
        let seg = { let w = w.clone(); seg.on_change(move |c, _, cx| { let v = V::from_code(c); let _ = w.update(cx, |p, cx| p.set_view(v, cx)); }) };
        let toggle = |id: &'static str, label: &'static str, on: bool, f: fn(bool) -> (Option<bool>, Option<bool>)| {
            let w = w.clone();
            Push::new(id, label).small().tone(if on { Tone::Lit } else { Tone::Plain })
                .on_click(move |_, _, cx| { let (a, b) = f(!on); let _ = w.update(cx, |p, cx| p.set_columns(a, b, cx)); })
        };
        div().flex().flex_none().items_center().gap(theme::sp(2.))
            .child(toggle("fx-show-strip", "Strip", strip, |v| (None, Some(v))))
            .child(toggle("fx-show-inserts", "Inserts", ins, |v| (Some(v), None)))
            .child(seg)
    }
}

impl Render for DetailBar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.merged { return div(); }
        let BarEnds { left, right } = self.ends(window, cx);
        div()
            .flex().flex_none().items_center().gap(theme::sp(3.)).px(theme::sp(3.)).min_h(px(theme::H_BAR))
            // Lighter panels P-a (Leo 2026-12-03): the line under the bar debossed; its top stays solid (D-picks).
            .bg(theme::c(theme::FILL_2)).border_t_1().border_b_1().border_color(line::clear())
            .child(line::edges(&[line::Side::Bottom], Some(line::Side::Top)))
            .text_size(px(theme::T_XS)).flex_wrap()
            .child(left).child(right)
    }
}


//! Togeda › Settings… (Cmd+,): the app's one "Togeda Settings" window (web guide 03-togeda-app.md "Settings", the old
//! app's App.mm showSettings), its own window beside the projects with three tabs as a row of buttons, the chosen one
//! blue. General: Open at Login, the version and Check for Updates…. Plug-ins: the
//! formats the picker lists, Keep plug-in windows in front, how many were found with Rescan. Places: the folders
//! listed under Places, Add Folder… and Remove. MIDI controllers are the MIDI menu's (Leo 2026-12-02). Short settings
//! text (Leo 2026-11-10): settings and numbers, a line only where something needs doing.
use super::audio::LiveOf;
use crate::audio::AudioStatus;
use crate::kit::{theme, Checkbox, Push, Tone};
use gpui::{Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum AppSettingsEvent { Close }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab { #[default] General, Plugins, Places }

impl Tab {
    const ALL: [(Tab, &'static str, &'static str); 3] =
        [(Tab::General, "general", "General"), (Tab::Plugins, "plugins", "Plug-ins"), (Tab::Places, "places", "Places")];
    #[cfg(test)]
    fn code(self) -> &'static str { Self::ALL.iter().find(|t| t.0 == self).map_or("general", |t| t.1) }
    #[cfg(test)]
    fn from_code(c: &str) -> Tab { Self::ALL.iter().find(|t| t.1 == c).map_or(Tab::General, |t| t.0) }
}

/// What the Mac's shell gives General (None where this system has none).
#[derive(Clone, Default)]
pub struct System {
    /// Open at Login now, and how to set it (true when it took).
    pub login: Option<(bool, Rc<dyn Fn(bool) -> bool>)>,
    /// Check for Updates… (Sparkle).
    pub check_updates: Option<Rc<dyn Fn()>>,
}

pub struct AppSettings {
    live: LiveOf,
    system: System,
    tab: Tab,
    status: AudioStatus,
    focus: FocusHandle,
    /// A guide picture: `status` stands for the app (guide-shots, no app running).
    picture: bool,
}

impl EventEmitter<AppSettingsEvent> for AppSettings {}

impl AppSettings {
    pub fn new(live: LiveOf, system: System, cx: &mut Context<Self>) -> Self {
        let status = live(cx).map(|l| l.audio()).unwrap_or_default();
        // The app's answers land in the connection's status: look at it a few times a second while this is open.
        cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(250)).await;
            let alive = this.update(cx, |m, cx| {
                let now = (m.live)(cx).map(|l| l.audio()).unwrap_or_default();
                if now.stamp != m.status.stamp { m.status = now; cx.notify(); }
            });
            if alive.is_err() { break; }
        }).detach();
        AppSettings { live, system, tab: Tab::default(), status, focus: cx.focus_handle(), picture: false }
    }
    /// A tab as `status` shows it, for the guide's picture (guide-shots draws it with no app).
    #[cfg(feature = "shots")]
    pub fn picture(status: AudioStatus, tab: Tab, cx: &mut Context<Self>) -> Self {
        AppSettings { live: Rc::new(|_| None), system: System::default(), tab, status, focus: cx.focus_handle(), picture: true }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }

    fn general(&self, version: Option<String>, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        if let Some((on, set)) = self.system.login.clone() {
            body = body.child(div().flex().flex_col().gap(theme::sp(1.)).child(Checkbox::new("open-at-login", "Open at login", on).on_toggle({
                let view = cx.entity().downgrade();
                move |on, _, cx| {
                    if set(on) { view.update(cx, |m, cx| { if let Some(l) = &mut m.system.login { l.0 = on; } cx.notify(); }).ok(); }
                }
            })).child(grey("Togeda starts in the background. Its window doesn't open.")));
        }
        let mut row = div().flex().items_center().gap(theme::sp(3.))
            .child(match version { Some(v) if !v.is_empty() => format!("Version {v}"), _ => "Version: the Togeda app isn't connected".into() });
        if let Some(check) = self.system.check_updates.clone() {
            row = row.child(Push::new("check-updates", "Check for Updates…").small().on_click(move |_, _, _| check()));
        }
        body.child(row)
    }

    fn plugins(&self, live: bool) -> gpui::Div {
        let st = &self.status;
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        if !live { return body.child(grey("The plug-in host isn't running.")); }
        if let Some(set) = &st.settings {
            let mut formats = div().flex().flex_wrap().gap(theme::sp(4.));
            for f in &set.formats {
                let (of, name) = (self.live.clone(), f.clone());
                formats = formats.child(Checkbox::new(SharedString::from(format!("format-{f}")), f.clone(), set.shown(f))
                    .on_toggle(move |on, _, cx| if let Some(l) = of(cx) { l.set_format(&name, on) }));
            }
            let of = self.live.clone();
            body = body
                .child(div().flex().flex_col().gap(theme::sp(1.))
                    .child(div().flex().flex_wrap().items_center().gap(theme::sp(3.)).child("List in Togeda:").child(formats))
                    .child(grey("Projects that already use a format you turn off still load its plug-ins.")))
                .child(div().flex().flex_col().gap(theme::sp(1.)).child(Checkbox::new("in-front", "Keep plug-in windows in front", set.in_front)
                    .on_toggle(move |on, _, cx| if let Some(l) = of(cx) { l.set_in_front(on) }))
                    .child(grey("Plug-in windows stay above Togeda, and open where you left them.")));
        }
        let of = self.live.clone();
        body.child(div().flex().items_center().gap(theme::sp(2.))
            .child(if st.scanning { format!("Looking for plug-ins… {} found", st.plugins) } else { format!("{} plug-ins found", st.plugins) })
            .child(Push::new("rescan", "Rescan").small().on_click(move |_, _, cx| if let Some(l) = of(cx) { l.rescan() })))
    }

    fn places(&self, live: bool) -> gpui::Div {
        let st = &self.status;
        let mut body = div().flex().flex_col().gap(theme::sp(2.));
        if !live { return body.child(grey("Places work once the Togeda app is running.")); }
        if st.places.is_empty() { body = body.child(grey("No folders. Add them here or from Places in the browser.")); }
        for p in &st.places {
            let (of, id) = (self.live.clone(), p.id.clone());
            body = body.child(div().flex().items_center().gap(theme::sp(3.))
                .child(div().flex_1().min_w_0().child(p.name.clone()))
                .child(Push::new(SharedString::from(format!("remove-{}", p.id)), "Remove").small()
                    .on_click(move |_, _, cx| if let Some(l) = of(cx) { l.remove_place(&id) })));
        }
        if st.can_add_place {
            let of = self.live.clone();
            body = body.child(div().flex().child(Push::new("add-place", "Add Folder…").small()
                .on_click(move |_, _, cx| if let Some(l) = of(cx) { l.add_place() })));
        }
        body.child(grey("Folders of samples and stems Togeda lists under Places."))
    }
}

fn grey(s: impl Into<SharedString>) -> gpui::Div { div().text_color(theme::c(theme::FG_2)).child(s.into()) }

impl Render for AppSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live = (self.live)(cx);
        let version = live.as_ref().map(|l| l.version());
        let has_live = live.is_some() || self.picture;
        // The tabs: a row of buttons, the chosen one blue (on or selected, nothing else).
        let tabs = div().flex().gap(theme::sp(0.5)).children(Tab::ALL.iter().map(|&(t, code, label)| {
            Push::new(SharedString::from(format!("settings-{code}")), label).small().tone(if t == self.tab { Tone::Main } else { Tone::Plain })
                .on_click(cx.listener(move |m, _, _, cx| { m.tab = t; cx.notify(); }))
        }));
        let page = match self.tab {
            Tab::General => self.general(version, cx),
            Tab::Plugins => self.plugins(has_live),
            Tab::Places => self.places(has_live),
        };
        div()
            .id("app-settings")
            .size_full()
            .flex()
            .flex_col()
            .gap(theme::sp(4.))
            .pt(theme::sp(3.))
            .px(theme::sp(4.))
            .pb(theme::sp(4.))
            .bg(theme::c(theme::FILL_1_SOLID))
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_SM))
            .font_family(theme::font_family())
            .track_focus(&self.focus)
            // Esc closes the window, as Cmd+W.
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(AppSettingsEvent::Close) }))
            .child(tabs)
            .child(div().flex_1().min_h_0().child(page))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tabs_round_trip() {
        for (t, code, _) in Tab::ALL { assert_eq!(Tab::from_code(code), t); assert_eq!(t.code(), code); }
        assert_eq!(Tab::from_code("nope"), Tab::General);
    }
}

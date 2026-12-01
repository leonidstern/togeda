//! Togeda › Settings… (Cmd+,): the app's one Settings window (web guide 03-togeda-app.md "Settings"), as a sheet
//! over the editor with four tabs. General: Open at Login, the version and Check for Updates…. Plug-ins: the
//! formats the picker lists, Keep plug-in windows in front, how many were found with Rescan. MIDI: the
//! controllers (Use, Feedback). Places: the folders listed under Places, Add Folder… and Remove. Short settings
//! text (Leo 2026-11-10): settings and numbers, a line only where something needs doing.
use super::audio::{controllers, LiveOf};
use crate::audio::AudioStatus;
use crate::kit::{sheet, theme, Checkbox, Push, Seg, Tone};
use gpui::{App, Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum AppSettingsEvent { Close }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab { #[default] General, Plugins, Midi, Places }

impl Tab {
    const ALL: [(Tab, &'static str, &'static str); 4] =
        [(Tab::General, "general", "General"), (Tab::Plugins, "plugins", "Plug-ins"), (Tab::Midi, "midi", "MIDI"), (Tab::Places, "places", "Places")];
    fn code(self) -> &'static str { Self::ALL.iter().find(|t| t.0 == self).map_or("general", |t| t.1) }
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
        AppSettings { live, system, tab: Tab::default(), status, focus: cx.focus_handle() }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }

    fn general(&self, version: Option<String>, cx: &mut Context<Self>) -> gpui::Div {
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        if let Some((on, set)) = self.system.login.clone() {
            body = body.child(Checkbox::new("open-at-login", "Open at Login", on).on_toggle({
                let view = cx.entity().downgrade();
                move |on, _, cx| {
                    if set(on) { view.update(cx, |m, cx| { if let Some(l) = &mut m.system.login { l.0 = on; } cx.notify(); }).ok(); }
                }
            }));
        }
        let mut row = div().flex().items_center().gap(theme::sp(3.))
            .child(div().flex_1().child(match version { Some(v) if !v.is_empty() => format!("Togeda {v}"), _ => "Togeda".into() }));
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
                .child(div().flex().flex_col().gap(theme::sp(1.5)).child(grey("Formats")).child(formats))
                .child(Checkbox::new("in-front", "Keep plug-in windows in front", set.in_front)
                    .on_toggle(move |on, _, cx| if let Some(l) = of(cx) { l.set_in_front(on) }));
        }
        let of = self.live.clone();
        body.child(div().flex().items_center().gap(theme::sp(2.))
            .child(div().flex_1().child(if st.scanning { format!("{} found, looking for more", st.plugins) } else { format!("{} found", st.plugins) }))
            .child(Push::new("rescan", "Rescan").small().on_click(move |_, _, cx| if let Some(l) = of(cx) { l.rescan() })))
    }

    fn places(&self, live: bool) -> gpui::Div {
        let st = &self.status;
        let mut body = div().flex().flex_col().gap(theme::sp(2.));
        if !live { return body.child(grey("Places work once the Togeda app is running.")); }
        if st.places.is_empty() { body = body.child(grey("No folders yet.")); }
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
        body
    }
}

fn grey(s: impl Into<SharedString>) -> gpui::Div { div().text_color(theme::c(theme::FG_2)).child(s.into()) }

impl Render for AppSettings {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let live = (self.live)(cx);
        let version = live.as_ref().map(|l| l.version());
        let has_live = live.is_some();
        let view = cx.entity().downgrade();
        let mut tabs = Seg::new("settings-tab", self.tab.code()).fill();
        for (_, code, label) in Tab::ALL { tabs = tabs.item(code, label); }
        let tabs = tabs.on_change(move |v: &SharedString, _, cx: &mut App| {
            let t = Tab::from_code(v);
            view.update(cx, |m, cx| { m.tab = t; cx.notify(); }).ok();
        });
        let page = match self.tab {
            Tab::General => self.general(version, cx),
            Tab::Plugins => self.plugins(has_live),
            Tab::Midi => controllers(&self.status, has_live, &self.live),
            Tab::Places => self.places(has_live),
        };
        let body = div().flex().flex_col().gap(theme::sp(4.))
            .child(tabs)
            .child(div().min_h(theme::sp(40.)).child(page))
            .child(div().flex().justify_end().child(Push::new("settings-done", "Done").tone(Tone::Main)
                .on_click(cx.listener(|_, _, _, cx| cx.emit(AppSettingsEvent::Close)))));
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, ev: &KeyDownEvent, _, cx| if ev.keystroke.key == "escape" { cx.emit(AppSettingsEvent::Close) }))
            .child(sheet::sheet("Settings", 440.0, body))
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

//! Togeda › Settings… (Cmd+,): the app's one "Togeda Settings" window (web guide 03-togeda-app.md "Settings", the old
//! app's App.mm showSettings), its own window beside the projects with two tabs as a row of buttons, the chosen one
//! blue. General: Open at Login, Zoom, Agent (who the Chat asks), the version and Check for Updates…. Theme: Paper or Custom, and Custom's tuner (a theme
//! to start from, its mode, its seeds and track colors as drag values; panels::theme_tuner, Leo 2026-12-08). Plug-ins: the
//! formats the picker lists, Keep plug-in windows in front, how many were found with Rescan. No Places tab (the browser's Places
//! went, Leo 2026-12-02). MIDI controllers are the MIDI menu's (Leo 2026-12-02). Short settings
//! text (Leo 2026-11-10): settings and numbers, a line only where something needs doing.
use crate::kit::theme::UiType;
use super::audio::LiveOf;
use crate::audio::AudioStatus;
use crate::kit::{theme, theme_live, Checkbox, Push, Select, Tone};
use crate::kit::scroll::ScrollBar;
use super::theme_tuner::{self as tt, Tunes, Tuner};
use gpui::{Context, EventEmitter, FocusHandle, KeyDownEvent, SharedString, Window, div, prelude::*, px};
use std::rc::Rc;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq)]
pub enum AppSettingsEvent { Close }

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab { #[default] General, Theme, Plugins }

impl Tab {
    const ALL: [(Tab, &'static str, &'static str); 3] =
        [(Tab::General, "general", "General"), (Tab::Theme, "theme", "Theme"), (Tab::Plugins, "plugins", "Plug-ins")];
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
    /// Custom's tuner.
    tuner: Tuner,
}

impl Tunes for AppSettings {
    fn tuner(&self) -> &Tuner { &self.tuner }
    fn tuner_mut(&mut self) -> &mut Tuner { &mut self.tuner }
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
        AppSettings { live, system, tab: Tab::default(), status, focus: cx.focus_handle(), picture: false, tuner: Tuner::new(cx) }
    }
    /// A tab as `status` shows it, for the guide's picture (guide-shots draws it with no app).
    #[cfg(feature = "shots")]
    pub fn picture(status: AudioStatus, tab: Tab, cx: &mut Context<Self>) -> Self {
        AppSettings { live: Rc::new(|_| None), system: System::default(), tab, status, focus: cx.focus_handle(), picture: true, tuner: Tuner::new(cx) }
    }
    pub fn focus_handle(&self) -> &FocusHandle { &self.focus }
    /// Shows a tab.
    pub fn show_tab(&mut self, t: Tab, cx: &mut Context<Self>) { self.tab = t; cx.notify(); }
    /// Theme › Custom: the custom theme in use for this Mac; the first time, the theme in use as a file to tune.
    pub fn use_custom(&mut self, cx: &mut Context<Self>) {
        if theme_live::exists() && theme_live::reload().is_ok() { theme::save_theme(theme_live::KEY); } else { self.tuner.write(cx); }
        cx.refresh_windows();
        cx.notify();
    }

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
        // Zoom (Leo 2026-12-04, "build ui zoom in settings as well"): the whole editor bigger or smaller, this Mac only.
        let mut zoom = Select::new("ui-zoom", SharedString::from(crate::app::zoom::percent().to_string())).width(90.);
        for p in crate::app::zoom::STEPS { zoom = zoom.option(SharedString::from(p.to_string()), SharedString::from(format!("{p} %"))); }
        body = body.child(div().flex().items_center().gap(theme::sp(3.)).child("Zoom").child(zoom.on_change(|p: &SharedString, _, cx| {
            if let Ok(p) = p.parse() { crate::app::zoom::set(p, cx); }
        })));
        // Agent (Leo 2026-12-11, "do recs" on the other-agents check): who the Chat's Ask starts, headless and locked
        // down to this project's togeda commands (editor_core::agent_ask::Runner).
        use editor_core::agent_ask::Runner;
        let mut agent = Select::new("agent-runner", SharedString::from(Runner::saved().code())).width(160.);
        for r in Runner::ALL { agent = agent.option(SharedString::from(r.code()), SharedString::from(r.product())); }
        body = body.child(div().flex().flex_col().gap(theme::sp(1.))
            .child(div().flex().items_center().gap(theme::sp(3.)).child("Agent").child(agent.on_change(cx.listener(|_, c: &SharedString, _, cx| {
                Runner::from_code(c).save();
                cx.refresh_windows();
                cx.notify();
            }))))
            .child(grey("Ask in the Chat starts it on the project's folder. It changes only this project.")));
        let mut row = div().flex().items_center().gap(theme::sp(3.))
            .child(match version { Some(v) if !v.is_empty() => format!("Version {v}"), _ => format!("Version {}", env!("CARGO_PKG_VERSION")) });
        if let Some(check) = self.system.check_updates.clone() {
            row = row.child(Push::new("check-updates", "Check for Updates…").small().on_click(move |_, _, _| check()));
        }
        body.child(row)
    }

    /// Theme (Leo 2026-12-04, "just build a theme thing"; the tuner here since Leo 2026-12-08, "add this to theme in
    /// settings"): a setting of this Mac, every window redraws in it. Custom is the tuner's theme: picked, it starts
    /// from the theme in use, and every move of its values redraws the app.
    fn theme(&mut self, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let custom = theme::theme_key() == theme_live::KEY;
        let mut themes = Select::new("theme", theme::theme_key()).width(160.);
        for t in theme::THEMES { themes = themes.option(t.key, t.name); }
        themes = themes.option(theme_live::KEY, "Custom");
        let themes = themes.on_change(cx.listener(|me, key: &SharedString, _, cx| {
            if key.as_ref() == theme_live::KEY { me.use_custom(cx); } else { theme::save_theme(key); cx.refresh_windows(); }
            cx.notify();
        }));
        let row = |label: &str| div().flex().items_center().gap(theme::sp(3.)).child(div().w(px(theme::H_TRACK * 1.25)).flex_none().child(label.to_string()));
        let mut body = div().id("settings-theme").size_full().flex().flex_col().gap(theme::sp(3.)).overflow_y_scroll()
            .child(row("Theme").child(themes));
        if custom {
            let p = tt::parts(self, cx);
            body = body
                .child(row("Start from").child(p.from))
                .child(row("Mode").child(p.mode))
                .child(div().flex().flex_col().gap(theme::sp(1.)).child(grey("Hold a value and move up or down, Shift for finer steps.")).child(p.seeds))
                .child(div().flex().flex_col().gap(theme::sp(1.)).child("Track colors").child(p.palette).children(p.palette_note));
            let err = theme_live::LAST_ERROR.lock().unwrap().clone().or_else(|| Some(self.tuner.said.clone()).filter(|s| !s.is_empty()));
            if let Some(e) = err { body = body.child(div().text_color(theme::c(theme::DANGER)).child(e)); }
        }
        body.scroll_bar("settings-theme")
    }

    fn plugins(&self, live: bool) -> gpui::Div {
        let st = &self.status;
        let mut body = div().flex().flex_col().gap(theme::sp(3.));
        if !live { return body.child(grey(super::audio::needs_engine("Plug-ins"))); }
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
            Tab::General => self.general(version, cx).into_any_element(),
            Tab::Theme => self.theme(cx).into_any_element(),
            Tab::Plugins => self.plugins(has_live).into_any_element(),
        };
        div()
            .id("app-settings")
            .size_full()
            .flex()
            .flex_col()
            .gap(theme::sp(4.))
            .p(px(theme::INSET_SHEET))
            .bg(theme::c(theme::FILL_2_SOLID))
            .text_color(theme::c(theme::FG))
            .text_size(px(theme::T_XS))
            .ui_type()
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

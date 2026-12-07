//! The picture track's Track View (Leo 2026-12-05, "do recs" B on the picture track page): with the picture track
//! picked (its header clicked, D2), the Detail View shows it the way Main shows its chain, as cards: the picture itself
//! (docked here, or a button to bring it here), Timing (frame rate, start timecode, offset, sync, the 2-pop), Cut (the
//! cut playing, its cut marks, Add New Cut, Conform), Display (timecode burn-in, Keep on Top, Lock Picture, the
//! window) and Share (a picture copy, Spot Video, the guide audio). Every control runs what the menus run.
use super::Timeline;
use crate::commands;
use crate::kit::{theme, Checkbox, Push, Select};
use crate::picture_mount as pm;
use gpui::{AnyElement, App, Entity, IntoElement, ParentElement, Styled, Window, div, px};

/// One card: its title row, then its rows (the plug-in cards' fill and corners).
fn card(title: &str, rows: Vec<AnyElement>) -> gpui::Div {
    div().flex_none().w(px(theme::P_PANEL_SM)).h_full().flex().flex_col().overflow_hidden()
        .bg(theme::c(theme::FILL_2)).rounded(px(theme::R2))
        .child(div().flex_none().h(px(theme::H_CTL)).px(px(theme::INSET_CARD)).flex().items_center()
            .text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(title.to_string()))
        .child(div().flex_1().min_h_0().flex().flex_col().gap(px(theme::SPACE_TIGHT)).px(px(theme::INSET_CARD)).pb(px(theme::INSET_CARD)).children(rows))
}
/// A label on the left and its control on the right, a control's height.
fn row(label: &str, control: impl IntoElement) -> AnyElement {
    div().flex().items_center().justify_between().gap(px(theme::SPACE_GAP)).h(px(theme::H_CTL))
        .child(div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(label.to_string()))
        .child(control).into_any_element()
}
fn note(s: impl Into<String>) -> AnyElement {
    div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG_2)).child(s.into()).into_any_element()
}
fn run(a: fn() -> Box<dyn gpui::Action>) -> impl Fn(&gpui::ClickEvent, &mut Window, &mut App) + 'static {
    move |_, w, cx| w.dispatch_action(a(), cx)
}

/// The cut marks: (number, seconds of the project, timecode), for the Cut card's list.
pub(super) fn cut_marks(song: &project::types::Song, tc: f64, rate: crate::panels::timecode::Rate) -> Vec<(usize, f64, String)> {
    pm::cut_secs(song).into_iter().enumerate()
        .map(|(k, s)| (k + 1, s, crate::panels::timecode::tc_at(tc, song.picture.at, rate, s))).collect()
}

impl Timeline {
    /// The Track View body for the picture track: the cards, left to right.
    pub(crate) fn picture_track_view(&self, me: Entity<Timeline>, window: &mut Window, cx: &App) -> Option<AnyElement> {
        let _ = window;
        let f = self.facts(cx)?;
        let song = &f.song;
        let weak = me.downgrade();
        let tl = move |f: fn(&mut Timeline, &mut gpui::Context<Timeline>)| { let w = weak.clone(); move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| { w.update(cx, |t, cx| f(t, cx)).ok(); } };
        let v = self.picture.as_ref().map(|p| p.read(cx));
        let docked = self.docked_picture(cx);
        let (w, h) = (f.video["w"].as_f64().unwrap_or(16.0).max(1.0), f.video["h"].as_f64().unwrap_or(9.0).max(1.0));

        // The picture: docked here (its own bar stays: In Sync, Pin, Float), else a button to bring it here.
        let is_docked = docked.is_some();
        let picture = match docked {
            Some(pv) => div().flex_none().h_full().aspect_ratio((w / h) as f32).max_w(gpui::relative(0.4)).overflow_hidden()
                .rounded(px(theme::R2)).bg(theme::c(theme::EDGE)).child(pv).into_any_element(),
            None => card("Picture", vec![
                note(if self.picture_on { "In its own window." } else { "Hidden." }),
                Push::new("pv-dock", "Show Here").small().on_click(tl(|t, cx| { if !t.picture_on { t.toggle_picture(cx); } t.dock_picture(true, cx); })).into_any_element(),
            ]).into_any_element(),
        };

        // Timing.
        use editor_core::panels::timecode::{RATES, rate_id, frames_to_tc};
        let mut rate = Select::new("pv-rate", rate_id(f.rate)).small().width(theme::P_FIELD).disabled(f.locked);
        for (id, label, _) in RATES.iter() { rate = rate.option(*id, *label); }
        let wr = me.downgrade();
        let rate = rate.on_change(move |id, _, cx| {
            let Some(r) = RATES.iter().find(|r| r.0 == id.as_ref()).map(|r| (r.2.fps, r.2.df)) else { return };
            wr.update(cx, |t, cx| { t.write("Frame Rate", cx, |e| e.set_video_rate(r)); cx.notify(); }).ok();
        });
        let sync = match v.and_then(|v| v.sync()) { Some(0) => "In Sync".to_string(), Some(n) => format!("{}{} f", if n < 0 { "−" } else { "+" }, n.abs()), None => "—".to_string() };
        let offset = crate::picture_row::offset_text(v.map_or_else(|| editor_core::picture_edit::Person::load().offset, |v| v.person().offset));
        let mut timing = vec![
            row("Frame Rate", rate),
            row("Start Timecode", Push::new("pv-start", frames_to_tc(f.tc, f.rate)).small().on_click(run(|| Box::new(commands::SetStartTimecode)))),
            row("Offset", Push::new("pv-offset", offset).small().on_click(run(|| Box::new(commands::PictureOffset)))),
            row("Sync", div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(sync)),
        ];
        if let Some(p) = v.and_then(|v| v.pop()) { timing.push(note(p.text.clone())); }

        // Cut: the cut playing, its marks (a click goes there), Add New Cut, Conform.
        let cuts = self.picture_cuts(cx);
        let playing = cuts.iter().find(|c| c.3).map(|c| c.0.clone()).unwrap_or_default();
        let mut pick = Select::new("pv-cut", playing).small().width(theme::P_LABEL_LG).disabled(f.locked);
        for c in &cuts { pick = pick.option(c.0.clone(), format!("{} · {}", c.1, c.2)); }
        let wc = me.downgrade();
        let pick = pick.on_change(move |id, _, cx| { let id = id.to_string(); wc.update(cx, |t, cx| t.use_cut(&id, cx)).ok(); });
        let marks = cut_marks(song, f.tc, f.rate);
        let mut cut: Vec<AnyElement> = vec![row("Playing", pick), note(format!("{} cut mark{}", marks.len(), if marks.len() == 1 { "" } else { "s" }))];
        for (n, secs, tc) in marks {
            let wm = me.downgrade();
            cut.push(crate::kit::row::ListRow::new(("pv-mark", n), format!("{n}  {tc}"))
                .on_click(move |_, _, cx| { wm.update(cx, |t, cx| t.go_to_secs(secs, cx)).ok(); }).into_any_element());
        }
        cut.push(div().flex().gap(px(theme::SPACE_TIGHT))
            .child(Push::new("pv-new", "Add New Cut…").small().disabled(f.locked).on_click(run(|| Box::new(commands::NewCut))))
            .child(Push::new("pv-conform", "Conform…").small().disabled(cuts.len() < 2).on_click(run(|| Box::new(commands::CompareCuts))))
            .into_any_element());

        // Display.
        let overlay = v.is_some_and(|v| v.person().overlay.on);
        let display = vec![
            Checkbox::new("pv-burn", "Timecode Burn-in", overlay).on_toggle(|_, w, cx| w.dispatch_action(Box::new(commands::PictureOverlay), cx)).into_any_element(),
            Checkbox::new("pv-top", "Keep on Top", self.picture_top.is_some()).on_toggle(|_, w, cx| w.dispatch_action(Box::new(commands::PictureOnTop), cx)).into_any_element(),
            Checkbox::new("pv-lock", "Lock Picture", f.locked).on_toggle(|_, w, cx| w.dispatch_action(Box::new(commands::LockPicture), cx)).into_any_element(),
            row("Window", Push::new("pv-float", if is_docked { "Float" } else { "Dock Here" }).small().on_click(tl(|t, cx| { let d = t.picture.as_ref().is_some_and(|p| p.read(cx).docked()); if !t.picture_on { t.toggle_picture(cx); } t.dock_picture(!d, cx); }))),
        ];

        // Share.
        let shared = song.picture.copy.is_some();
        let guide = song.picture.guide.as_ref().and_then(|g| song.tracks.iter().find(|t| &t.id == g)).map(|t| t.name.clone());
        let share = vec![
            note("Others play the picture from a copy you share."),
            if shared { Push::new("pv-share", "Stop Sharing…").small().on_click(run(|| Box::new(commands::StopSharingPicture))).into_any_element() }
            else { Push::new("pv-share", "Share Picture Copy…").small().on_click(run(|| Box::new(commands::SharePicture))).into_any_element() },
            Push::new("pv-spot", "Spot Video…").small().disabled(f.locked).on_click(run(|| Box::new(commands::SpotVideo))).into_any_element(),
            match guide {
                Some(n) => row("Guide Audio", div().text_size(px(theme::T_XS)).text_color(theme::c(theme::FG)).child(n)),
                None => row("Guide Audio", Push::new("pv-guide", "Add").small().disabled(!f.video["code"].is_null()).on_click(tl(|t, cx| t.add_guide(cx)))),
            },
        ];

        Some(div().size_full().flex().gap(px(theme::SPACE_TIGHT)).p(px(theme::INSET_CARD)).bg(theme::c(theme::PAGE))
            .child(picture)
            .child(card("Timing", timing))
            .child(card("Cut", cut))
            .child(card("Display", display))
            .child(card("Share", share))
            .into_any_element())
    }
}

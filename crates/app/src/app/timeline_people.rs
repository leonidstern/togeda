//! Collaborators in the toolbar and on the timeline, and Follow (web Toolbar.tsx `PersonMenu`, main.tsx `followStep`;
//! the rules are `editor_core::presence`). Each person in the room is an avatar in their color; its menu has Follow
//! or Stop Following and Go to Playhead. Their playheads are thin lines in their color while they play.
use super::*;
use crate::kit::menu::{Menu, MenuItem};
use crate::presence::{Act, Follow, Mine, Person};
use gpui::{anchored, deferred, point, ClickEvent, Pixels, Point};

/// Who else is here, who this window follows, and the open avatar menu.
#[derive(Default)]
pub(in crate::app) struct Crowd {
    pub people: Vec<Person>,
    pub follow: Option<Follow>,
    /// The view as following last set it (x, beats per pixel's inverse): a different one is the person scrolling.
    set_view: Option<(f64, f64)>,
    arm: bool,
    menu: Option<(Point<Pixels>, String)>,
}

impl Timeline {
    /// What this window sends of itself (collab.rs asks about every 40 ms).
    pub(crate) fn mine(&self) -> Mine {
        Mine { play: self.want_playing.then_some(self.view.playhead), view: self.view_range(), sel: self.sel.ids().to_vec() }
    }

    /// The room changed: keep the list and let following look at it.
    pub(crate) fn set_people(&mut self, people: Vec<Person>, cx: &mut Context<Self>) {
        self.crowd.people = people;
        self.follow_step();
        cx.notify();
    }

    /// Their play, stops, jumps and view move this window's playhead and view.
    fn follow_step(&mut self) {
        let Some(mut f) = self.crowd.follow.take() else { return };
        if self.rec.is_some() || self.midi_rec.is_some() || self.rec_busy {
            // A take runs: someone else's transport must not stop or move it.
            *self.shared.status.lock().unwrap() = format!("Recording, so you're no longer following {}.", f.user);
            self.crowd.set_view = None;
            return;
        }
        let (here, at) = (self.want_playing, if self.want_playing { self.view.playhead } else { self.stopped_at });
        let jump = 0.75 * self.data.project.bpm / 60.0;
        let mut keep = true;
        for act in f.step(&self.crowd.people, here, at, jump) {
            match act {
                Act::Locate(b) => { self.relocate(b); self.show(b); }
                Act::Play => if !self.want_playing { self.toggle_play() },
                Act::Stop => if self.want_playing { self.toggle_play() },
                Act::View(s, e) => { self.set_view(s, e); self.crowd.arm = true; self.crowd.set_view = None; }
                Act::Left => {
                    *self.shared.status.lock().unwrap() = format!("{} left, so you're no longer following.", f.user);
                    keep = false;
                }
            }
        }
        if self.want_playing { self.crowd.set_view = None; self.crowd.arm = false; } // the view pages with the playhead then
        if keep { self.crowd.follow = Some(f); } else { self.crowd.set_view = None; }
    }

    /// Following ends: the person's own Space or Stop, or scrolling the view.
    pub(super) fn stop_following(&mut self) {
        if let Some(f) = self.crowd.follow.take() {
            *self.shared.status.lock().unwrap() = format!("Stopped following {}.", f.user);
            self.crowd.set_view = None;
        }
    }

    /// Called each frame: a view that is not the one following set means the person scrolled or zoomed.
    pub(super) fn check_follow_scroll(&mut self) {
        if self.crowd.follow.is_none() { return; }
        let now = (self.view.x_beats, self.view.ppb);
        if self.crowd.arm { self.crowd.arm = false; self.crowd.set_view = Some(now); return; }
        if self.want_playing { return; }
        if let Some(v) = self.crowd.set_view {
            if (v.0 - now.0).abs() > 1e-6 || (v.1 - now.1).abs() > 1e-9 { self.stop_following(); }
        }
    }

    fn follow_person(&mut self, key: &str) {
        match self.crowd.follow.take() {
            Some(f) if f.key == key => { self.crowd.follow = Some(f); self.stop_following(); }
            _ => {
                let Some(p) = self.crowd.people.iter().find(|p| p.key == key) else { return };
                *self.shared.status.lock().unwrap() = format!("Following {}: their play, stops and jumps move your playhead and view. Space or Stop stops following.", p.user);
                self.crowd.follow = Some(Follow::new(p));
                self.crowd.set_view = None;
                self.follow_step();
            }
        }
    }

    fn person_items(&self, key: &str, cx: &mut Context<Self>) -> Vec<MenuItem> {
        let Some(p) = self.crowd.people.iter().find(|p| p.key == key) else { return vec![] };
        let on = self.crowd.follow.as_ref().is_some_and(|f| f.key == key);
        let (me, k) = (cx.entity().downgrade(), key.to_string());
        let go = p.play;
        let (me2, k2) = (me.clone(), k.clone());
        vec![
            MenuItem::new(if on { format!("Stop Following {}", p.user) } else { format!("Follow {}", p.user) }, move |_, cx| {
                me.update(cx, |t, cx| { t.crowd.menu = None; t.follow_person(&k); cx.notify(); }).ok();
            }),
            MenuItem::new("Go to Playhead", move |_, cx| {
                me2.update(cx, |t, cx| {
                    t.crowd.menu = None;
                    let _ = &k2;
                    if let Some(b) = go { t.relocate(b); t.show(b); }
                    cx.notify();
                }).ok();
            }).disabled(go.is_none()),
        ]
    }

    /// The avatars in the toolbar.
    /// The others' avatars as the old toolbar's (web `Avatar`): 24 px circles in their color, overlapping by 6 px,
    /// a 2 px ring of the toolbar's grey (the accent while following them), the initial in the page's dark. `one`:
    /// a narrow window keeps one and a "+N".
    pub(super) fn people_chips(&self, one: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let mut row = div().id("people").flex_none().flex().items_center();
        let shown = if one { 1 } else { 5 };
        let n = self.crowd.people.len();
        for (i, p) in self.crowd.people.iter().take(shown).enumerate() {
            let on = self.crowd.follow.as_ref().is_some_and(|f| f.key == p.key);
            let key = p.key.clone();
            let words = format!("{}{}: click to follow their playback or go to their playhead", p.user, if p.play.is_some() { ", playing" } else { "" });
            row = row.child(crate::info::tip(
                div().id(("person", i)).flex_none().size(theme::sp(6.)).rounded_full().flex().items_center().justify_center()
                    .when(i > 0, |d| d.ml(-theme::sp(1.5)))
                    .bg(theme::c(project::PALETTE[p.color % project::PALETTE.len()])).text_size(px(theme::T_XS)).font_weight(gpui::FontWeight::MEDIUM).text_color(theme::c(theme::PAGE))
                    .border_2().border_color(theme::c(if on { theme::ACCENT } else { theme::FILL_2_SOLID }))
                    .child(crate::pins::initial(&p.user))
                    .on_click(cx.listener(move |t, ev: &ClickEvent, window, cx| {
                        let at = ev.position();
                        let at = point(at.x, at.y + theme::sp(5.));
                        if crate::kit::menu::native(cx) {
                            let items = t.person_items(&key, cx);
                            crate::kit::menu::pop(items, at, window, cx, |_, _| {});
                        } else {
                            t.crowd.menu = Some((at, key.clone()));
                        }
                        cx.notify();
                    })),
                words,
            ));
        }
        if n > shown {
            row = row.child(div().flex_none().ml(-theme::sp(1.5)).h(theme::sp(6.)).min_w(theme::sp(6.)).px(theme::sp(1.)).rounded_full().flex().items_center().justify_center()
                .bg(theme::c(theme::FILL_3_SOLID)).border_2().border_color(theme::c(theme::FILL_2_SOLID))
                .text_size(px(theme::T_XS)).font_weight(gpui::FontWeight::MEDIUM).text_color(theme::c(theme::WHITE)).child(format!("+{}", n - shown)));
        }
        row
    }

    /// Our own menu where the system's is not used (Linux, tests).
    pub(super) fn people_menu(&self, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let (at, key) = self.crowd.menu.clone()?;
        let items = self.person_items(&key, cx);
        let me = cx.entity().downgrade();
        let close = move |_: &mut Window, cx: &mut App| { me.update(cx, |t, cx| { t.crowd.menu = None; cx.notify(); }).ok(); };
        Some(deferred(anchored().position(at).child(div().occlude().child(Menu::new("people-menu", items).min_w(160.).on_close(close)))).with_priority(1).into_any_element())
    }

    /// Where the others play, for the painter: beat and color.
    pub(super) fn people_playheads(&self) -> Vec<(f64, u32)> {
        self.crowd.people.iter().filter_map(|p| Some((p.play?, project::PALETTE[p.color % project::PALETTE.len()]))).collect()
    }
}

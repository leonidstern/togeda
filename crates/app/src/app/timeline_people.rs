//! Collaborators in the toolbar and on the timeline, and Follow (web Toolbar.tsx `PersonMenu`, main.tsx `followStep`;
//! the rules are `editor_core::presence`). Each person in the room is an avatar in their color; its menu has Follow
//! or Stop Following and Go to Playhead. Their playheads are thin lines in their color while they play; their
//! pointers (an arrow with their name), the clips they selected (a ring with their name), their selected time and a
//! clip they drag (a dashed ghost) show in their color too (web main.tsx `scenePeople`, canvas.ts PUX-41).
use super::*;
use crate::kit::menu::{Menu, MenuItem};
use crate::presence::{Act, Drag as DragOut, Follow, Mine, Person};
use crate::rows::Slot;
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
    /// The Session View once opened: what it shows of me there, and where it draws the others.
    pub session: Option<gpui::WeakEntity<crate::session_view::SessionView>>,
}


impl Timeline {
    /// What this window sends of itself (collab.rs asks about every 40 ms): the playhead, the view, the selection,
    /// the pointer over the tracks and a clip drag in progress; in Session View its selection and focused slot.
    pub(crate) fn mine(&self, cx: &App) -> Mine {
        let doc = self.doc.as_ref().map(|d| d.read(cx));
        let mut m = Mine {
            play: self.want_playing.then_some(self.view.playhead),
            view: self.view_range(),
            sel: self.sel.ids().to_vec(),
            session: self.in_session,
            range: self.range(cx).map(|r| (r.s / project::PPQ, r.e / project::PPQ, r.tracks)),
            track: doc.and_then(|d| d.selected_track.clone()),
            ..Default::default()
        };
        if self.in_session {
            if let Some(v) = self.crowd.session.as_ref().and_then(|v| v.upgrade()) {
                (m.slot, m.sel) = v.read(cx).here();
            }
            return m;
        }
        m.cursor = self.pointer.and_then(|(x, y)| {
            let (ax, ay) = (x - self.view.lanes_x(), y - self.view.top());
            if ax < 0.0 || ay < 0.0 || self.in_main(y) { return None; }
            let beat = self.view.x_beats + ax as f64 / self.view.ppb;
            let tracks = &self.data.project.tracks;
            let key = match self.data.rows.at(ay + self.view.y_px)? {
                Slot::Lane(t, k) => format!("{}/{}", tracks.get(t)?.id, tracks.get(t)?.lanes.get(k)?.id),
                s => tracks.get(s.track())?.id.clone(),
            };
            Some((beat.max(0.0), key))
        });
        if let (Some(d), Some(doc)) = (self.drag.as_ref().filter(|d| d.moved && (d.mode != editor_core::edit::Mode::Move || !matches!(d.hit.zone, Zone::Body))), doc) {
            let spec = self.spec(d, cx);
            let p = edit::plan(&self.data.project, &spec);
            m.drag = edit::grabbed(&self.data.project, &spec, &p).and_then(|(ti, s, len, moved)| {
                DragOut::of(&doc.song, &d.hit.id, &self.data.project.tracks.get(ti)?.id, s, len, moved)
            });
        }
        m
    }

    /// The room changed: keep the list and let following look at it; the Session View draws them too.
    pub(crate) fn set_people(&mut self, people: Vec<Person>, cx: &mut Context<Self>) {
        if let Some(v) = self.crowd.session.as_ref().and_then(|v| v.upgrade()) {
            let p = people.clone();
            v.update(cx, |v, cx| v.set_people(p, cx));
        }
        self.crowd.people = people;
        self.follow_step();
        cx.notify();
    }

    /// The others on the timeline (those in the arrangement; a person in Session View shows only their playhead).
    pub(in crate::app) fn people_ov(&self, cx: &App) -> super::PeopleOv {
        let mut ov = super::PeopleOv::default();
        if self.crowd.people.is_empty() { return ov; }
        let tracks = &self.data.project.tracks;
        let row_of = |id: &str| tracks.iter().position(|t| t.id == id);
        let song = self.doc.as_ref().map(|d| d.read(cx).song.clone());
        for p in self.crowd.people.iter().filter(|p| !p.session) {
            let color = project::PALETTE[p.color % project::PALETTE.len()];
            if let Some((beat, t, lane)) = p.cursor_row()
                && let Some(i) = row_of(t).filter(|i| !self.data.rows.hidden(*i))
            {
                let k = lane.and_then(|l| tracks[i].lanes.iter().position(|x| x.id == l)).filter(|k| *k < self.data.rows.lanes_of(i));
                let y = match k {
                    Some(k) => self.data.rows.lane_top(i, k) + self.data.rows.lane_h() / 2.0,
                    None => self.data.rows.top(i) + self.data.rows.track_h_of(i) / 2.0,
                };
                ov.cursors.push((beat, y - 4.0, color, p.user.clone()));
            }
            if let (Some(d), Some(song)) = (&p.drag, &song)
                && let (Some(i), Some(end)) = (row_of(&d.track), d.end_beats(song))
                && end > d.s
            {
                ov.ghosts.push((i, d.s, end - d.s, color));
            }
            if let Some((s, e, ts)) = &p.range {
                let rows: Vec<usize> = ts.iter().filter_map(|t| row_of(t)).collect();
                if !rows.is_empty() { ov.ranges.push((*s, *e, rows, color)); }
            }
            for id in &p.sel {
                if !self.sel.contains(id) { ov.sel.entry(id.clone()).or_insert((color, p.user.clone())); }
            }
        }
        ov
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
